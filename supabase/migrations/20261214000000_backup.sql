create table devices(user_id uuid default auth.uid() references auth.users on delete cascade, device_id uuid, name text, primary key(user_id,device_id));
create table oplog_remote(user_id uuid default auth.uid(),device_id uuid,seq bigint,ts bigint,tbl text,pk text,op text,payload bytea not null,nonce bytea not null check(octet_length(nonce)=24),key_id text default 'v1',
 primary key(user_id,device_id,seq),foreign key(user_id,device_id) references devices on delete cascade);
create table snapshots(user_id uuid default auth.uid(),device_id uuid,revision bigint generated always as identity,ts timestamptz default now(),sha256 text not null,blob_path text not null,key_id text default 'v1',full_snapshot boolean not null,
 primary key(user_id,device_id,revision),foreign key(user_id,device_id) references devices on delete cascade);
create table commands(user_id uuid default auth.uid(),device_id uuid,id uuid default gen_random_uuid(),created_at timestamptz default now(),state text default 'pending',kind text default 'sealed',args jsonb not null,result jsonb,sig text not null,primary key(user_id,device_id,id),foreign key(user_id,device_id) references devices on delete cascade);
create table heartbeats(user_id uuid default auth.uid(),device_id uuid,ts timestamptz default now(),primary key(user_id,device_id),foreign key(user_id,device_id) references devices on delete cascade);
create extension if not exists vector with schema extensions;
create table web_search(user_id uuid default auth.uid(),device_id uuid,source text,pk bigint,body text not null, embedding extensions.vector,primary key(user_id,device_id,source,pk),foreign key(user_id,device_id) references devices on delete cascade);
do $$
declare t text;
begin
 foreach t in array array['devices','oplog_remote','snapshots','commands','heartbeats','web_search'] loop
 execute format('alter table %I enable row level security',t);
 execute format('create policy owner on %I for all to authenticated using (auth.uid()=user_id) with check (auth.uid()=user_id)',t);
 execute format('revoke all on %I from anon,authenticated',t);
 execute format('grant select,insert on %I to authenticated',t);
 end loop;
end $$;
grant update on devices,heartbeats,web_search to authenticated;
grant update(state,result) on commands to authenticated;
grant delete on web_search to authenticated;
create function claim_mail(device uuid,mail uuid) returns boolean language sql security invoker set search_path=public as $$
 update commands set state='claimed' where device_id=device and id=mail and state='pending' returning true
$$;
create function finish_mail(device uuid,mail uuid,outcome text) returns void language sql security invoker set search_path=public as $$
 update commands set state='done',result=jsonb_build_object('outcome',outcome) where device_id=device and id=mail and state='claimed'
$$;
create function clear_search(device uuid) returns void language sql security invoker set search_path=public as $$
 delete from web_search where device_id=device
$$;
create function backup_owner() returns uuid language sql stable security invoker as $$select auth.uid()$$;
insert into storage.buckets(id,name,public,file_size_limit) values('jarvis','jarvis',false,9000000);
create policy read_backup on storage.objects for select to authenticated using
 (bucket_id='jarvis' and (storage.foldername(name))[1]=auth.uid()::text);
create policy write_backup on storage.objects for insert to authenticated with check
 (bucket_id='jarvis' and (storage.foldername(name))[1]=auth.uid()::text);
alter publication supabase_realtime add table commands;
create function snapshot_due(device uuid) returns boolean language sql stable security invoker set search_path=public as $$
 select not exists(select 1 from snapshots where device_id=device and full_snapshot and ts>=now()-interval '7 days')
$$;
create function replace_search(device uuid, entries jsonb) returns void language plpgsql security invoker set search_path=public,extensions as $$
begin
 delete from web_search where device_id=device;
 insert into web_search(device_id,source,pk,body,embedding)
 select device,item->>'source',(item->>'pk')::bigint,item->>'body',(item->>'embedding')::vector from jsonb_array_elements(entries) item;
end $$;
