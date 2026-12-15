import {search} from './search.mjs'
const e = process.env
const results = await search({url:e.SUPABASE_URL,device:e.JARVIS_DEVICE,anon:e.SUPABASE_ANON_KEY,
  token:e.SUPABASE_TOKEN,recovery:e.JARVIS_RECOVERY,query:'Notebook'})
if (results.length!==1 || results[0]!=='blue notebook') throw Error('Search failed')
