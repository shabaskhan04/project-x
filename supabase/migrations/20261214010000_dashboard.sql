create table dashboard_reports(
 user_id uuid default auth.uid(), device_id uuid, updated_at timestamptz not null default now(),
 box text not null check(octet_length(box)<=1000000),
 primary key(user_id,device_id), foreign key(user_id,device_id) references devices on delete cascade
);
create table dashboard_mail(
 user_id uuid default auth.uid(), device_id uuid, id uuid,
 created_at timestamptz not null default now(),
 kind text not null check(kind in ('ask','fact','chunk','settings')),
 box text not null check(octet_length(box)<=65536),
 primary key(user_id,device_id,id), foreign key(user_id,device_id) references devices on delete cascade
);
create index dashboard_recent on dashboard_mail(user_id,device_id,created_at desc);
create table dashboard_results(
 user_id uuid default auth.uid(), device_id uuid, id uuid,
 box text not null check(octet_length(box)<=65536),
 primary key(user_id,device_id,id),
 foreign key(user_id,device_id,id) references dashboard_mail on delete cascade
);
do $$ declare t text; begin
 foreach t in array array['dashboard_reports','dashboard_mail','dashboard_results'] loop
 execute format('alter table %I enable row level security',t);
 execute format('create policy owner on %I for all to authenticated using (auth.uid()=user_id) with check (auth.uid()=user_id)',t);
 execute format('revoke all on %I from anon,authenticated',t);
 execute format('grant select,insert on %I to authenticated',t);
 end loop;
end $$;
grant update(box,updated_at) on dashboard_reports to authenticated;
