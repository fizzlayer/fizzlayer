-- Gateway and live stream credentials follow Supabase Auth account changes.
-- Uses synthetic users only. All fixtures roll back.
-- Run on a linked project:
--   supabase db query --linked --file supabase/tests/gateway_account_revoke.sql
-- n=1 is banned, n=2 is soft-deleted, n=3 changes password then email,
-- n=4 owns a separate workspace that n=1 is an admin of.
begin;
create temporary table revoke_results(label text);
create function pg_temp.revoke_assert(ok boolean, label text) returns void
language plpgsql as $$ begin
  if ok is distinct from true then raise exception 'Gateway revoke assertion failed: %', label; end if;
  insert into pg_temp.revoke_results values(label);
end $$;

create temporary table revoke_ids as
select n, gen_random_uuid() auth_id, gen_random_uuid() customer_id, gen_random_uuid() workspace_id,
  gen_random_uuid() gateway_id, gen_random_uuid() approval_id, gen_random_uuid() approved_id
from generate_series(1, 4) n;

insert into auth.users(id, email, encrypted_password, is_anonymous)
select auth_id, 'revoke-' || auth_id || '@example.invalid', 'old-password-hash', false from revoke_ids;
insert into public.fizz_customers(id, auth_user_id, username)
select customer_id, auth_id, 'rv_' || left(replace(customer_id::text, '-', ''), 16) from revoke_ids;
insert into gateway.workspaces(id, customer_id) select workspace_id, customer_id from revoke_ids;
insert into gateway.members(workspace_id, user_id, role)
select workspace_id, auth_id, 'owner' from revoke_ids
union all
select (select workspace_id from revoke_ids where n = 4), auth_id, 'admin' from revoke_ids where n = 1
union all
select (select workspace_id from revoke_ids where n = 1), auth_id, 'admin' from revoke_ids where n = 4;
insert into gateway.gateways(id, workspace_id, name, mode, public_url)
select gateway_id, workspace_id, 'gw' || n, 'shared', 'https://gw.example.invalid/mcp' from revoke_ids;
insert into gateway.registration_tokens(gateway_id, token_hash)
select gateway_id, extensions.digest(gateway_id::text, 'sha256') from revoke_ids;

-- Every user mints a token on their own gateway. n=1 also holds one on n=4's
-- gateway, and n=4 holds one on n=1's gateway.
insert into gateway.client_tokens(gateway_id, user_id, name, jti, expires_at)
select gateway_id, auth_id, 'own', gen_random_uuid()::text, now() + interval '1 day' from revoke_ids
union all
select (select gateway_id from revoke_ids where n = 4), auth_id, 'shared', gen_random_uuid()::text, now() + interval '1 day'
from revoke_ids where n = 1
union all
select (select gateway_id from revoke_ids where n = 1), auth_id, 'shared', gen_random_uuid()::text, now() + interval '1 day'
from revoke_ids where n = 4;

insert into gateway.approvals(id, gateway_id, workspace_id, server_name, tool_name, args_hash, status, expires_at)
select approval_id, gateway_id, workspace_id, 'sample', 'ping', repeat('cd', 32), 'pending', now() + interval '10 minutes'
from revoke_ids
union all
select approved_id, gateway_id, workspace_id, 'sample', 'ping', repeat('ef', 32), 'approved', now() + interval '10 minutes'
from revoke_ids;
insert into gateway.phone_calls(workspace_id, approval_id, status, phone, dial_status)
select workspace_id, approval_id, 'reserved', '+14155550123', 'queued' from revoke_ids;
insert into public.fizz_stream_tokens(token_hash, customer_id, expires_at)
select extensions.digest(customer_id::text, 'sha256'), customer_id, now() + interval '15 minutes' from revoke_ids;

create function pg_temp.live_tokens(p_user uuid) returns bigint language sql as $$
  select count(*) from gateway.client_tokens where user_id = p_user and revoked_at is null $$;
create function pg_temp.gateway_status(p_gateway uuid) returns text language sql as $$
  select status from gateway.gateways where id = p_gateway $$;
create function pg_temp.live_registration(p_gateway uuid) returns boolean language sql as $$
  select exists(select 1 from gateway.registration_tokens where gateway_id = p_gateway and revoked_at is null) $$;
create function pg_temp.stream_tokens(p_customer uuid) returns bigint language sql as $$
  select count(*) from public.fizz_stream_tokens where customer_id = p_customer $$;

create temporary table revoke_before as
select g.id, g.config_revision, (select f.revision from gateway.hosted_fleet f where f.id) fleet_revision
from gateway.gateways g join revoke_ids i on i.gateway_id = g.id;

-- Metadata updates leave every credential alone.
update auth.users set raw_user_meta_data = '{"audit":true}' where id in (select auth_id from revoke_ids);
select pg_temp.revoke_assert((select count(*) from gateway.client_tokens t join revoke_ids i on i.gateway_id = t.gateway_id
  where t.revoked_at is null) = 6, 'metadata update keeps client tokens');

-- Ban.
update auth.users set banned_until = now() + interval '1 day' where id = (select auth_id from revoke_ids where n = 1);
select pg_temp.revoke_assert(pg_temp.live_tokens(auth_id) = 0, 'ban revokes client tokens the user minted, on any gateway')
from revoke_ids where n = 1;
select pg_temp.revoke_assert(not exists(select 1 from gateway.client_tokens t where t.gateway_id = i.gateway_id
  and t.revoked_at is null), 'ban revokes client tokens others minted on the owner''s gateway') from revoke_ids i where n = 1;
select pg_temp.revoke_assert(pg_temp.gateway_status(gateway_id) = 'disabled', 'ban disables owned gateway') from revoke_ids where n = 1;
select pg_temp.revoke_assert(g.config_revision > b.config_revision, 'ban bumps the gateway config revision')
from gateway.gateways g join revoke_before b on b.id = g.id join revoke_ids i on i.gateway_id = g.id where i.n = 1;
select pg_temp.revoke_assert((select f.revision from gateway.hosted_fleet f where f.id) > (select max(fleet_revision) from revoke_before),
  'ban bumps the hosted fleet revision');
select pg_temp.revoke_assert(not pg_temp.live_registration(gateway_id), 'ban revokes registration token') from revoke_ids where n = 1;
select pg_temp.revoke_assert(not exists(select 1 from gateway.approvals a where a.workspace_id = i.workspace_id
  and a.status in ('pending', 'approved')), 'ban expires open approvals') from revoke_ids i where n = 1;
select pg_temp.revoke_assert((select c.dial_status from gateway.phone_calls c where c.workspace_id = i.workspace_id) = 'failed',
  'ban stops queued approval calls') from revoke_ids i where n = 1;
select pg_temp.revoke_assert(pg_temp.stream_tokens(customer_id) = 0, 'ban removes stream tokens') from revoke_ids where n = 1;
select pg_temp.revoke_assert(public.fizz_gateway(auth_id, 'context', '{}')->>'error' = 'unauthorized',
  'banned user cannot call the control plane') from revoke_ids where n = 1;
select pg_temp.revoke_assert(public.fizz_gateway(auth_id, 'list_tokens',
  jsonb_build_object('gateway_id', (select gateway_id from revoke_ids where n = 4)))->>'error' = 'unauthorized',
  'banned user cannot act in a workspace they do not own') from revoke_ids where n = 1;
select gateway.apply_caps(workspace_id) from revoke_ids where n = 1;
select pg_temp.revoke_assert(pg_temp.gateway_status(gateway_id) = 'disabled', 'plan caps keep a suspended owner''s gateway disabled')
from revoke_ids where n = 1;

-- The other owner's workspace keeps running.
select pg_temp.revoke_assert(pg_temp.gateway_status(gateway_id) = 'active', 'ban leaves another owner''s gateway active') from revoke_ids where n = 4;
select pg_temp.revoke_assert(exists(select 1 from gateway.client_tokens t where t.gateway_id = i.gateway_id
  and t.user_id = i.auth_id and t.revoked_at is null), 'ban leaves the other owner''s own token') from revoke_ids i where n = 4;
select pg_temp.revoke_assert(pg_temp.live_registration(gateway_id), 'ban leaves the other owner''s registration token') from revoke_ids where n = 4;
select pg_temp.revoke_assert((select a.status from gateway.approvals a where a.id = i.approval_id) = 'pending',
  'ban leaves the other owner''s approvals') from revoke_ids i where n = 4;
select pg_temp.revoke_assert(exists(select 1 from gateway.members m where m.user_id = (select auth_id from revoke_ids where n = 1)
  and m.workspace_id = i.workspace_id), 'ban keeps the membership row for a later unban') from revoke_ids i where n = 4;
select pg_temp.revoke_assert(public.fizz_gateway(auth_id, 'list_tokens', jsonb_build_object('gateway_id', gateway_id)) ? 'tokens',
  'the other owner can still use the control plane') from revoke_ids where n = 4;

-- Lifting the ban lets plan caps restore the gateway. Revoked credentials stay revoked.
update auth.users set banned_until = null where id = (select auth_id from revoke_ids where n = 1);
select gateway.apply_caps(workspace_id) from revoke_ids where n = 1;
select pg_temp.revoke_assert(pg_temp.gateway_status(gateway_id) = 'active', 'unban restores the gateway within plan caps') from revoke_ids where n = 1;
select pg_temp.revoke_assert(not pg_temp.live_registration(gateway_id), 'unban does not restore the registration token') from revoke_ids where n = 1;
select pg_temp.revoke_assert(public.fizz_gateway(auth_id, 'context', '{}') ? 'workspace_id', 'unbanned user can call the control plane')
from revoke_ids where n = 1;

-- Soft deletion.
update auth.users set deleted_at = now() where id = (select auth_id from revoke_ids where n = 2);
select pg_temp.revoke_assert(pg_temp.live_tokens(auth_id) = 0, 'deletion revokes client tokens') from revoke_ids where n = 2;
select pg_temp.revoke_assert(pg_temp.gateway_status(gateway_id) = 'disabled', 'deletion disables owned gateway') from revoke_ids where n = 2;
select pg_temp.revoke_assert(not pg_temp.live_registration(gateway_id), 'deletion revokes registration token') from revoke_ids where n = 2;
select pg_temp.revoke_assert((select a.status from gateway.approvals a where a.id = i.approved_id) = 'expired',
  'deletion expires approved approvals') from revoke_ids i where n = 2;
select pg_temp.revoke_assert(pg_temp.stream_tokens(customer_id) = 0, 'deletion removes stream tokens') from revoke_ids where n = 2;
select pg_temp.revoke_assert(public.fizz_gateway(auth_id, 'context', '{}')->>'error' = 'unauthorized',
  'deleted user cannot call the control plane') from revoke_ids where n = 2;

-- Password change revokes what the user minted and leaves machine credentials running.
update auth.users set encrypted_password = 'new-password-hash' where id = (select auth_id from revoke_ids where n = 3);
select pg_temp.revoke_assert(pg_temp.live_tokens(auth_id) = 0, 'password change revokes client tokens') from revoke_ids where n = 3;
select pg_temp.revoke_assert(pg_temp.stream_tokens(customer_id) = 0, 'password change removes stream tokens') from revoke_ids where n = 3;
select pg_temp.revoke_assert(pg_temp.gateway_status(gateway_id) = 'active', 'password change keeps the gateway active') from revoke_ids where n = 3;
select pg_temp.revoke_assert(pg_temp.live_registration(gateway_id), 'password change keeps the registration token') from revoke_ids where n = 3;
select pg_temp.revoke_assert((select a.status from gateway.approvals a where a.id = i.approval_id) = 'pending',
  'password change keeps approvals') from revoke_ids i where n = 3;
select pg_temp.revoke_assert(public.fizz_gateway(auth_id, 'context', '{}') ? 'workspace_id', 'password change keeps control plane access')
from revoke_ids where n = 3;

-- Email change does the same for a token minted afterwards.
insert into gateway.client_tokens(gateway_id, user_id, name, jti, expires_at)
select gateway_id, auth_id, 'after password', gen_random_uuid()::text, now() + interval '1 day' from revoke_ids where n = 3;
update auth.users set email = 'changed-' || id || '@example.invalid' where id = (select auth_id from revoke_ids where n = 3);
select pg_temp.revoke_assert(pg_temp.live_tokens(auth_id) = 0, 'email change revokes client tokens') from revoke_ids where n = 3;

select pg_temp.revoke_assert(pg_temp.live_tokens(auth_id) = 1 and pg_temp.stream_tokens(customer_id) = 1,
  'other users keep their own credentials') from revoke_ids where n = 4;
select pg_temp.revoke_assert(has_function_privilege('authenticated', 'gateway.account_suspended(uuid)', 'execute') is false
  and has_function_privilege('anon', 'public.fizz_auth_changed()', 'execute') is false, 'helpers are not callable by clients');

select count(*) as passed_assertions, 'gateway account revoke' as coverage from revoke_results;
rollback;
