import {argon2idAsync} from './node_modules/@noble/hashes/argon2.js'
import {sha256} from './node_modules/@noble/hashes/sha2.js'
import {xchacha20poly1305} from './node_modules/@noble/ciphers/chacha.js'

const bytes = s => new TextEncoder().encode(s)
const text = b => new TextDecoder('utf-8',{fatal:true}).decode(b)

export async function search({url, device, anon, token, recovery, query, plain}) {
  if (!(url.startsWith('https://') || url === 'http://127.0.0.1:54321') ||
      !/^[a-f0-9-]{36}$/i.test(device) || !query.trim()) throw Error()
  async function row(table, filter) {
    const r = await fetch(url+'/rest/v1/'+table+'?device_id=eq.'+device+'&limit=1&'+filter, {
      headers:{apikey:anon,Authorization:'Bearer '+token}, redirect:'error',
      signal:AbortSignal.timeout(30000)
    })
    if (!r.ok) throw Error()
    const [value] = await r.json()
    return value
  }
  const matches = []
  function add(value) {
    if (typeof value === 'string' && value.toLowerCase().includes(query.toLowerCase()) && matches.length<50)
      matches.push(value.slice(0,4096))
  }
  if (plain) {
    const response = await fetch(url+"/rest/v1/web_search?device_id=eq."+device+"&select=body&limit=1000",{headers:{apikey:anon,Authorization:"Bearer "+token},redirect:"error",signal:AbortSignal.timeout(30000)})
    if (!response.ok) throw Error()
    for(const entry of await response.json()) add(entry.body)
    return matches
  }
  const key = await argon2idAsync(bytes(recovery),sha256(bytes('jarvis-backup-v1/'+device)),{m:32768,t:3,p:1,dkLen:32})
  const owner = (await row("devices","select=user_id")).user_id
  async function block(id) {
    if (!/^[a-f0-9]{64}$/.test(id)) throw Error()
    const response = await fetch(url+'/storage/v1/object/jarvis/'+owner+'/'+device+'/'+id,{
      headers:{apikey:anon,Authorization:'Bearer '+token},redirect:'error',signal:AbortSignal.timeout(30000)
    })
    if (!response.ok || +response.headers.get('content-length')>9000000) throw Error()
    const data = new Uint8Array(await response.arrayBuffer())
    return text(xchacha20poly1305(key,data.subarray(0,24),bytes(id)).decrypt(data.subarray(24)))
  }
  try {
    const latest = await row('snapshots','order=revision.desc')
    const [,delta] = JSON.parse(await block(latest.blob_path))
    const ids = delta.chunks ?? JSON.parse(await block((await row('snapshots',
      'full_snapshot=eq.true&revision=lte.'+latest.revision+'&order=revision.desc')).blob_path))[1].chunks
    for (const id of ids) {
      for (const line of (await block(id)).trimEnd().split('\n')) {
        const fields = JSON.parse(line)
        if (!fields.at(-1)) add(fields[2])
      }
      if (matches.length===50) break
    }
    return matches
  } finally { key.fill(0) }
}
