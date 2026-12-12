// Transport only. The operator's HTTPS edge forwards to this loopback API
// with the local Host header. Never publish the Node listener or serve UI here.
import { createRelayServer } from './live-server.mjs'
export { createRelayServer }

if (import.meta.main) {
  const [flag,appOrigin,portFlag,port] = process.argv.slice(2)
  try {
    if (flag !== '--app-origin' || !(process.argv.length === 4 ||
        (process.argv.length === 6 && portFlag === '--port' &&
         /^\d{1,5}$/.test(port) && Number(port) <= 65535))) throw new Error('usage')
    const relay = createRelayServer({appOrigin})
    relay.on('error',()=>{console.error('Cannot open relay.');process.exit(1)})
    relay.listen(Number(port ?? 4318),'127.0.0.1',()=>{
      console.log('http://127.0.0.1:' + relay.address().port)
    })
  } catch {
    console.error('Usage: node scripts/relay-server.mjs --app-origin https://app.example [--port 0..65535]')
    process.exit(2)
  }
}
