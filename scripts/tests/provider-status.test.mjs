// Node 24 + a C compiler. No installed provider, secret, user account or
// traffic required. Exercise the actual entry point and subprocess boundary.
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { chmodSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'

const script = fileURLToPath(new URL('../provider-status.mjs', import.meta.url))
const platform = ['darwin','linux'].includes(process.platform)
function run(args, auth, version = null) {
  const r = spawnSync(process.execPath, [script, ...args], {
    encoding: 'utf8', timeout: 12000,
    env: { PATH: '/untrusted', CODEX_HOME: '/not-real', OPENAI_API_KEY: 'imaginary-marker' },
  })
  assert.equal(r.status, auth === 'not_checked' ? 2 : auth === 'login_reported' ? 0 : 1)
  assert.equal(r.stderr, '')
  assert.deepEqual(JSON.parse(r.stdout), {provider:'codex', version, auth, representative:'blocked'})
}
const check = path => ['codex','--executable',path,'--check-existing-login']

test('requires a local opt-in and a single exact command, no PATH lookup', () => {
  run(['codex'], 'not_checked')
  run(['other'], 'unsupported')
  run(['codex','--executable','codex'], 'unsupported')
  run([...check('codex'),'--extra'], 'unsupported')
  run(check('codex'), 'unsupported')
  run(check('/not/a/provider/codex'), platform ? 'unavailable' : 'unsupported')
})

test('native fixture receives fixed arguments, no project or inherited API settings, no raw output', {
  skip: !platform, timeout: 30000,
}, t => {
  const dir = mkdtempSync(join(realpathSync(tmpdir()), 'pigeon-probe-'))
  t.after(() => rmSync(dir, {recursive:true,force:true}))
  const exe = join(dir, 'codex')
  const c = join(dir, 'mock.c')
  const version = '0.170.0'
  function mock(body, v = version) {
    writeFileSync(c, `
      #include <stdio.h>
      #include <string.h>
      #include <stdlib.h>
      #include <unistd.h>
      int main(int argc, char **argv) {
        char buf[8192];
        if (!getcwd(buf,sizeof buf) || !strstr(buf,"/pigeon-check-")) return 88;
        if (getenv("OPENAI_API_KEY") || getenv("CODEX_HOME") || getenv("NODE_OPTIONS")) return 89;
        if (strcmp(getenv("PATH"),"/usr/bin:/bin") || getchar() != EOF) return 90;
        if (argc == 2 && strcmp(argv[1],"--version") == 0) {
          if (strcmp(buf,getenv("HOME"))) return 91;
          puts("codex-cli ${v}"); return 0;
        }
        if (argc != 3 || strcmp(argv[1],"login") || strcmp(argv[2],"status")) return 92;
        ${body}
      }`)
    assert.equal(spawnSync('/usr/bin/cc', [c, '-o', exe]).status, 0)
    chmodSync(exe, 0o700)
  }
  mock('fputs("Logged in using ChatGPT\\n",stderr); return 0;')
  run(check(exe),'login_reported', version)
  chmodSync(exe, 0o777)
  run(check(exe),'unsupported')
  chmodSync(exe, 0o700)
  const alias = join(dir,'link')
  symlinkSync(dir, alias)
  run(check(join(alias, 'codex')), 'unsupported')
  mock('fputs("Not logged in\\n",stderr); return 1;', '0.172.0-alpha.2')
  run(check(exe),'sign_in_required', '0.172.0-alpha.2')
  mock('return 0;', '99.99.99')
  run(check(exe),'unsupported', '99.99.99')
  mock('fputs("Logged in using ChatGPT\\n",stderr); return 1;')
  run(check(exe),'unknown', version)
  mock('fputs("Logged in using ChatGPT\\n",stderr); puts("imaginary-marker"); return 0;')
  run(check(exe),'unknown', version)
  mock('fputs("Logged in using an API key: imaginary-marker",stderr); return 0;')
  run(check(exe),'unknown', version)
  mock('for(int i=0;i<10000;i++) putchar(97); return 0;')
  run(check(exe),'unknown', version)
  mock('sleep(12); return 0;')
  run(check(exe),'unknown', version)
})
