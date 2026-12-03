-- Extend the Supabase Auth security trigger to cover the gateway tables and
-- live stream tokens.
--
-- Credential change (password, email, ban, deletion, anonymous):
--   client tokens the user minted, on any gateway, are revoked, and the
--   customer's live stream tokens are deleted. This mirrors fizz_sessions.
--   Registration tokens are machine credentials and are left alone here.
-- Suspension (ban, soft deletion, anonymous), for workspaces the user owns:
--   every client token on those gateways is revoked whoever minted it,
--   registration tokens are revoked, gateways are disabled with a config
--   revision bump, open approvals expire, and queued approval calls fail.
--   Workspaces owned by someone else are not disabled. The suspended user's
--   memberships stay, but public.fizz_gateway refuses the user as a caller.
-- gateway.apply_caps keeps a suspended owner's gateways disabled. After the
-- suspension is lifted it restores them within the plan caps as before. The
-- owner then rotates the registration token and mints new client tokens.

-- True when the Supabase Auth user is banned, soft-deleted, or anonymous, the
-- same test fizz_auth_changed uses. A missing user is not suspended.
create function gateway.account_suspended(p_user uuid)
returns boolean
language sql
stable
security definer
set search_path = ''
as $$
  select exists (
    select 1 from auth.users u
    where u.id = p_user
      and (u.banned_until > now() or u.deleted_at is not null or coalesce(u.is_anonymous, false))
  );
$$;

-- Same as 20261114000400_gateway_control_plane.sql, plus the suspended-owner branch.
create or replace function gateway.apply_caps(p_workspace uuid)
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_gw integer;
  v_srv integer;
begin
  if exists (
    select 1 from gateway.workspaces w
    join public.fizz_customers c on c.id = w.customer_id
    where w.id = p_workspace and gateway.account_suspended(c.auth_user_id)
  ) then
    update gateway.gateways g
    set status = 'disabled', config_revision = g.config_revision + 1
    where g.workspace_id = p_workspace and g.status <> 'disabled';
    return;
  end if;
  select pl.gateway_limit, pl.mcp_server_limit into v_gw, v_srv
  from gateway.limits(p_workspace) pl;
  if v_gw is null then
    update gateway.gateways g
    set status = 'active', config_revision = g.config_revision + 1
    where g.workspace_id = p_workspace and g.status <> 'active';
  else
    with ranked as (
      select id, row_number() over (order by created_at, id) as n
      from gateway.gateways
      where workspace_id = p_workspace
    )
    update gateway.gateways g
    set status = case when r.n <= v_gw then 'active' else 'disabled' end,
        config_revision = g.config_revision + 1
    from ranked r
    where g.id = r.id
      and g.status is distinct from (case when r.n <= v_gw then 'active' else 'disabled' end);
  end if;
  if v_srv is null then
    with touched as (
      update gateway.servers s
      set enabled = true
      from gateway.gateways g
      where s.gateway_id = g.id and g.workspace_id = p_workspace and s.enabled = false
      returning s.gateway_id
    )
    update gateway.gateways g
    set config_revision = g.config_revision + 1
    where g.id in (select distinct touched.gateway_id from touched);
  else
    with ranked as (
      select s.id, row_number() over (partition by s.gateway_id order by s.created_at, s.id) as n
      from gateway.servers s
      join gateway.gateways g on g.id = s.gateway_id
      where g.workspace_id = p_workspace
    ),
    touched as (
      update gateway.servers s
      set enabled = (r.n <= v_srv)
      from ranked r
      where s.id = r.id and s.enabled is distinct from (r.n <= v_srv)
      returning s.gateway_id
    )
    update gateway.gateways g
    set config_revision = g.config_revision + 1
    where g.id in (select distinct touched.gateway_id from touched);
  end if;
end;
$$;

-- Same as 20261119000100_gateway_open_new_servers.sql, plus the caller check.
-- Agent and fleet actions pass no user and authenticate by token instead.
create or replace function public.fizz_gateway(p_user uuid, p_action text, p_payload jsonb)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_payload jsonb := coalesce(p_payload, '{}'::jsonb);
begin
  if jsonb_typeof(v_payload) <> 'object' or p_action is null then
    return jsonb_build_object('error', 'invalid_request');
  end if;
  if p_user is not null and gateway.account_suspended(p_user) then
    return jsonb_build_object('error', 'unauthorized');
  end if;
  case p_action
    when 'context' then return gateway.ctl_context(p_user);
    when 'create_gateway' then return gateway.ctl_create(p_user, v_payload);
    when 'delete_gateway' then return gateway.ctl_delete(p_user, v_payload);
    when 'list_servers' then return gateway.ctl_servers(p_user, v_payload);
    when 'add_server' then return gateway.ctl_add_server(p_user, v_payload);
    when 'server_source' then return gateway.ctl_server_source(p_user, v_payload);
    when 'remove_server' then return gateway.ctl_remove_server(p_user, v_payload);
    when 'list_policies' then return gateway.ctl_policies(p_user, v_payload);
    when 'set_policy' then return gateway.ctl_set_policy(p_user, v_payload);
    when 'delete_policy' then return gateway.ctl_delete_policy(p_user, v_payload);
    when 'set_unreviewed' then return gateway.ctl_unreviewed(p_user, v_payload);
    when 'list_pins' then return gateway.ctl_pins(p_user, v_payload);
    when 'approve_pin' then return gateway.ctl_approve_pin(p_user, v_payload);
    when 'list_pin_alerts' then return gateway.ctl_pin_alerts(p_user, v_payload);
    when 'ack_pin_alert' then return gateway.ctl_ack_alert(p_user, v_payload);
    when 'list_approvals' then return gateway.ctl_approvals(p_user, v_payload);
    when 'decide_approval' then return gateway.ctl_decide_approval(p_user, v_payload);
    when 'render_source' then return gateway.ctl_render(p_user, v_payload);
    when 'agent_config' then return gateway.ctl_agent(v_payload);
    when 'agent_status' then return gateway.ctl_agent_status(v_payload);
    when 'fleet_config' then return gateway.ctl_fleet(v_payload);
    when 'fleet_status' then return gateway.ctl_fleet_status(v_payload);
    when 'insert_token' then return gateway.ctl_insert_token(p_user, v_payload);
    when 'list_tokens' then return gateway.ctl_tokens(p_user, v_payload);
    when 'revoke_token' then return gateway.ctl_revoke_token(p_user, v_payload);
    when 'rotate_registration' then return gateway.ctl_rotate(p_user, v_payload);
    else return jsonb_build_object('error', 'invalid_request');
  end case;
exception
  when unique_violation then
    return jsonb_build_object('error', 'conflict');
  when check_violation or not_null_violation or invalid_text_representation or invalid_parameter_value then
    return jsonb_build_object('error', 'invalid_request');
end;
$$;

-- Same as 20261106000000_verified_call_phones.sql, plus the gateway and stream rows.
create or replace function public.fizz_auth_changed() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  if old.encrypted_password is distinct from new.encrypted_password
    or old.email is distinct from new.email
    or old.banned_until is distinct from new.banned_until
    or old.deleted_at is distinct from new.deleted_at
    or old.is_anonymous is distinct from new.is_anonymous then
    delete from public.fizz_sessions where customer_id in
      (select id from public.fizz_customers where auth_user_id = new.id);
    delete from public.fizz_stream_tokens where customer_id in
      (select id from public.fizz_customers where auth_user_id = new.id);
    update gateway.client_tokens set revoked_at = now()
      where revoked_at is null and user_id = new.id;
  end if;
  if new.banned_until > now() or new.deleted_at is not null or coalesce(new.is_anonymous, false) then
    update public.fizz_agent_connections set revoked_at = now()
      where revoked_at is null and customer_id in (select id from public.fizz_customers where auth_user_id = new.id);
    update public.fizz_phone_devices set revoked_at = now()
      where revoked_at is null and sensor_id in (select s.id from public.fizz_sensors s
        join public.fizz_customers c on c.id = s.customer_id where c.auth_user_id = new.id);
    update public.fizz_sensors set api_key_hash = null, status = 'paused'
      where customer_id in (select id from public.fizz_customers where auth_user_id = new.id);
    update public.fizz_alert_rules set enabled = false where customer_id in
      (select id from public.fizz_customers where auth_user_id = new.id);
    update public.fizz_alert_events set notify_status = 'skipped', notify_error = 'Account suspended.'
      where notify_status in ('pending', 'sending') and customer_id in
        (select id from public.fizz_customers where auth_user_id = new.id);
    delete from public.fizz_phone_pairings where customer_id in
      (select id from public.fizz_customers where auth_user_id = new.id);
    delete from public.fizz_call_verifications where customer_id in
      (select id from public.fizz_customers where auth_user_id = new.id);
    update public.fizz_device_pairings set status = 'rejected', finished_at = now()
      where status in ('waiting', 'claimed') and customer_id in
        (select id from public.fizz_customers where auth_user_id = new.id);
    update gateway.client_tokens set revoked_at = now()
      where revoked_at is null and gateway_id in (select g.id from gateway.gateways g
        join gateway.workspaces w on w.id = g.workspace_id
        join public.fizz_customers c on c.id = w.customer_id where c.auth_user_id = new.id);
    update gateway.registration_tokens set revoked_at = now()
      where revoked_at is null and gateway_id in (select g.id from gateway.gateways g
        join gateway.workspaces w on w.id = g.workspace_id
        join public.fizz_customers c on c.id = w.customer_id where c.auth_user_id = new.id);
    update gateway.approvals set status = 'expired'
      where status in ('pending', 'approved') and workspace_id in (select w.id from gateway.workspaces w
        join public.fizz_customers c on c.id = w.customer_id where c.auth_user_id = new.id);
    update gateway.phone_calls set dial_status = 'failed'
      where status = 'reserved' and dial_status = 'queued' and workspace_id in (select w.id from gateway.workspaces w
        join public.fizz_customers c on c.id = w.customer_id where c.auth_user_id = new.id);
    perform gateway.apply_caps(w.id) from gateway.workspaces w
      join public.fizz_customers c on c.id = w.customer_id where c.auth_user_id = new.id;
  end if;
  return new;
end;
$$;

revoke execute on function public.fizz_auth_changed() from public, anon, authenticated, service_role;
revoke all on function public.fizz_gateway(uuid, text, jsonb) from public, anon, authenticated;
grant execute on function public.fizz_gateway(uuid, text, jsonb) to service_role;
revoke all on function gateway.account_suspended(uuid), gateway.apply_caps(uuid)
from public, anon, authenticated;
grant execute on function gateway.account_suspended(uuid), gateway.apply_caps(uuid) to service_role;
