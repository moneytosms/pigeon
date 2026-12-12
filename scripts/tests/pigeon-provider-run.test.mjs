import test from 'node:test'
import assert from 'node:assert/strict'
import {
  mkdirSync,
  mkdtempSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from 'node:fs'
import { join } from 'node:path'
import { execFileSync } from 'node:child_process'
import { runPigeonProvider } from '../pigeon-provider-run.mjs'

// Deterministic native stand-in. Never starts Codex or touches a real login.
test(
  'isolated representative: native subprocess, strict handshake, draft and refusal paths',
  { skip: !['linux', 'darwin'].includes(process.platform) },
  async (t) => {
    const dir = mkdtempSync(join(realpathSync('/tmp'), 'pigeon-test-'))
    const old = process.env.HOME
    process.env.HOME = dir
    t.after(() => {
      process.env.HOME = old
      rmSync(dir, { recursive: true, force: true })
    })
    mkdirSync(join(dir, '.pigeon-codex'), { mode: 0o700 })
    const executable = join(dir, 'codex')
    const request = {
      executable,
      question: 'Owner reviewed?',
      evidence: { passed: 7, failed: 2, skipped: 0 },
    }
    const refuse = (r) =>
      assert.rejects(runPigeonProvider(r), /^Error: Codex draft unavailable$/)
    const mock = String.raw`
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
int main(int argc,char **argv){
  setbuf(stdout,NULL);
  if(getenv("OPENAI_API_KEY")||getenv("NODE_OPTIONS")||!getenv("CODEX_HOME")) return 5;
  if(!strcmp(argv[1],"--version")) {puts("codex-cli 0.170.0");return 0;}
  if(!strcmp(argv[1],"login")&&!strcmp(argv[2],"status")) {fputs("Logged in using ChatGPT\n",stderr);return 0;}
  if(strcmp(argv[1],"app-server")||strcmp(argv[3],"stdio://")) return 2;
  char line[16384],cwd[4096];getcwd(cwd,sizeof(cwd));
  for(int n=0;fgets(line,sizeof(line),stdin);n++){
    if(n<5 && strstr(line,"Owner reviewed?"))return 2;
    if(n==0)printf("{\"id\":1,\"result\":{\"userAgent\":\"pigeon/0.170.0 (test)\",\"codexHome\":\"%s\"}}\n",getenv("CODEX_HOME"));
    if(n==2){
      printf("{\"id\":2,\"result\":{\"layers\":[],\"config\":{\"web_search\":\"disabled\",\"project_doc_max_bytes\":0,\"features\":{");
      for(int j=0;j<argc-1;j++)if(!strcmp(argv[j],"--disable"))printf("\"%s\":false,",argv[j+1]);
      puts("\"test\":false}}}}");
    }
    if(n==3)puts("{\"id\":3,\"result\":{\"data\":[]}}");
    if(n==4) {
      if(!strstr(line,"\"environments\":[]"))return 3;
      if(MODE==5 && !strstr(line,"\"model_verbosity\":\"high\""))return 4;
      printf("{\"id\":4,\"result\":{\"thread\":{\"id\":\"t\",\"ephemeral\":true,\"cliVersion\":\"0.170.0\",\"cwd\":\"%s\",\"environments\":%s,\"turns\":[]},\"cwd\":\"%s\",\"runtimeWorkspaceRoots\":[],\"instructionSources\":[],\"approvalPolicy\":\"never\",\"sandbox\":{\"type\":\"readOnly\",\"networkAccess\":false},\"modelProvider\":\"openai\"}}\n",cwd,MODE==1?"[{}]":"[]",cwd);
    }
    if(n==5 && MODE>=5 && MODE<=6){
      if(!strstr(line,"model/list")||strstr(line,"Owner reviewed?"))return 4;
      puts("{\"id\":5,\"result\":{\"data\":[],\"nextCursor\":\"second\"}}");continue;
    }
    if(n==6 && MODE>=5 && MODE<=6){
      if(!strstr(line,"second")||strstr(line,"Owner reviewed?"))return 4;
      if(MODE==5)puts("{\"id\":6,\"result\":{\"data\":[{\"model\":\"fixture-astra-model\",\"supportedReasoningEfforts\":[{\"reasoningEffort\":\"high\"}]}]}}");
      else puts("{\"id\":6,\"result\":{\"data\":[]}}");
      continue;
    }
    if(n==6 && MODE==7){
      if(!strstr(line,"inputText")||!strstr(line,"opaque evidence"))return 5;
      puts("{\"method\":\"item/completed\",\"params\":{\"threadId\":\"t\",\"turnId\":\"r\",\"item\":{\"type\":\"agentMessage\",\"text\":\"Tool fixture reply\"}}}");
      puts("{\"method\":\"turn/completed\",\"params\":{\"threadId\":\"t\",\"turn\":{\"id\":\"r\",\"status\":\"completed\"}}}");continue;
    }
    if((n==5 && (MODE<5||MODE>=7))||(n==7 && MODE==5)){
      if(MODE==5 && (!strstr(line,"fixture-astra-model")||!strstr(line,"high")||!strstr(line,"\"summary\":\"none\"")))return 4;
      if(!strstr(line,"\"environments\":[]")||!strstr(line,"Owner reviewed?")||!strstr(line,"passed\\\":7"))return 3;
      printf("{\"id\":%d,\"result\":{\"turn\":{\"id\":\"r\"}}}\n",n);
      if(MODE>=7){
        printf("{\"id\":99,\"method\":\"item/tool/call\",\"params\":{\"threadId\":\"t\",\"turnId\":\"r\",\"callId\":\"call-1\",\"tool\":\"%s\",\"arguments\":{}}}\n", MODE==7?"pigeon_find":"shell");continue;
      }
      if(MODE==2)puts("{\"id\":9,\"method\":\"item/commandExecution/requestApproval\"}");
      if(MODE==3)puts("{\"method\":\"item/started\",\"params\":{\"threadId\":\"t\",\"turnId\":\"r\",\"item\":{\"type\":\"fileChange\"}}}");
      if(MODE==4)sleep(5);
      puts("{\"method\":\"item/completed\",\"params\":{\"threadId\":\"t\",\"turnId\":\"r\",\"item\":{\"type\":\"agentMessage\",\"text\":\"Fixture reply\"}}}");
      puts("{\"method\":\"turn/completed\",\"params\":{\"threadId\":\"t\",\"turn\":{\"id\":\"r\",\"status\":\"completed\"}}}");
    }
  }
  return 0;
}`
    for (let mode = 0; mode < 9; mode++) {
      execFileSync('cc', ['-x', 'c', '-', '-o', executable, '-DMODE=' + mode], {
        input: mock,
      })
      const profile = mode === 5 || mode === 6 ? { model: 'fixture-astra-model', effort: 'high', summary: 'none', verbosity: 'high' } : undefined
      let reads = 0
      const readTools = mode >= 7 ? {
        tools: [{ name: 'pigeon_find', description: 'inspect scoped status', inputSchema: {type:'object',additionalProperties:false} }],
        async call(name, args) {
          assert.equal(name, 'pigeon_find')
          assert.deepEqual(args, {})
          ++reads
          return { ok: true, session: 'opaque evidence' }
        },
      } : undefined
      const inputs = { ...request, profile, readTools }
      if (!mode || mode === 5 || mode === 7)
        assert.deepEqual(await runPigeonProvider(inputs), {
          provider: 'codex',
          text: mode === 7 ? 'Tool fixture reply' : 'Fixture reply',
        })
      else await refuse({ ...inputs, signal: AbortSignal.timeout(900) })
      assert.equal(reads, mode === 7 ? 1 : 0)
    }
    for (const question of ['', '\u202e', 'x'.repeat(1001)])
      await refuse({ ...request, question })
    await refuse({
      ...request,
      evidence: { ...request.evidence, raw: 'transcript' },
    })
    writeFileSync(join(dir, '.pigeon-codex', 'config.toml'), '')
    await refuse(request)
  },
)
