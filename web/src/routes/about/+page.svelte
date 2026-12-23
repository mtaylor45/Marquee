<script lang="ts">
  // The running version, a check against the git remote, and a one-button
  // update that the host's update service carries out (pull, rebuild,
  // restart). The server can't restart itself; it leaves a request.
  import { onDestroy, onMount } from 'svelte';
  import { api } from '#lib/api';
  import Icon from '#lib/Icon.svelte';
  import { live } from '#lib/live.svelte';

  type Commit = { commit: string; short: string; date: string; subject: string };
  type About = {
    version: string; commit: string; commit_short: string; commit_date: string; commit_subject: string;
    source: string | null; project: string; self_update: boolean; self_update_reason: string | null;
  };
  type Check = {
    upstream: string; repository: string | null; running_known: boolean; checkout: string;
    latest: Commit; behind: number; ahead: number; up_to_date: boolean; commits: Commit[]; checked_at: string;
  };
  type Status = { state: string; message?: string; step?: string; target?: string; log?: string; running?: string };

  let about = $state<About | null>(null);
  let check = $state<Check | null>(null);
  let checking = $state(false);
  let checkError = $state('');
  let status = $state<Status>({ state: 'idle' });
  let startError = $state('');
  let restartedTo = $state('');
  let timer: ReturnType<typeof setTimeout> | undefined;
  let waitingSince = 0;

  const busy = $derived(['queued', 'running', 'restarting'].includes(status.state));
  // Pulled but not rebuilt: the checkout is ahead of what's running.
  const stale = $derived(!!check && !!about && check.up_to_date && check.running_known && check.checkout !== about.commit);
  const commitUrl = (c: string) => (check?.repository ? `${check.repository}/commit/${c}` : null);
  const when = (iso: string) => (iso ? new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' }) : '');

  onMount(async () => {
    about = await api('/api/about');
    status = await api('/api/about/update').catch(() => ({ state: 'idle' }));
    if (['queued', 'running', 'restarting'].includes(status.state)) follow();
    else runCheck();
  });
  onDestroy(() => clearTimeout(timer));

  async function runCheck() {
    checking = true;
    checkError = '';
    try { check = await api('/api/about/check'); }
    catch (e) { checkError = (e as Error).message; }
    finally { checking = false; }
  }

  async function update(force = false) {
    const what = force ? 'Rebuild and restart Marquee' : `Install ${check?.behind ?? ''} update${check?.behind === 1 ? '' : 's'}`;
    if (!confirm(`${what}? Building takes a few minutes. Marquee then restarts, so the lights stop for a moment and this page reconnects.`)) return;
    startError = '';
    try {
      status = await api('/api/about/update', { method: 'POST', json: { force } });
      waitingSince = Date.now();
      follow();
    } catch (e) { startError = (e as Error).message; }
  }

  // Poll the update; once it restarts, wait for the new build to answer.
  async function follow() {
    clearTimeout(timer);
    try {
      if (status.state === 'restarting' && status.target) {
        const h = await fetch('/api/health').then((r) => r.json()).catch(() => null);
        if (h?.commit === status.target) {
          restartedTo = h.commit;
          status = { ...status, state: 'done', message: 'Updated. Reloading…' };
          setTimeout(() => location.reload(), 1500);
          return;
        }
        if (Date.now() - waitingSince > 5 * 60_000) {
          status = { ...status, state: 'failed', message: "Marquee hasn't come back with the new version. On the server, check: journalctl -u marquee-update -u marquee" };
          return;
        }
      } else {
        const next = await api('/api/about/update');
        // A different build answering means the restart already happened.
        if (about && next.running && next.running !== about.commit) {
          restartedTo = next.running;
          status = { ...next, state: 'done', message: 'Updated. Reloading…' };
          setTimeout(() => location.reload(), 1500);
          return;
        }
        status = next;
        if (status.state === 'restarting') waitingSince = Date.now();
      }
    } catch { /* the server is restarting; keep waiting */ }
    if (['queued', 'running', 'restarting'].includes(status.state)) timer = setTimeout(follow, 2000);
    else if (status.state === 'done') runCheck();
  }
</script>

<div class="page-head">
  <div class="stack-sm">
    <a class="btn btn-plain back" href="/settings"><Icon name="caret-left" />Settings</a>
    <h1 class="large-title">About Marquee</h1>
  </div>
</div>

{#if about}
  <section class="card" aria-labelledby="version-h">
    <h2 id="version-h" class="title-3">Version</h2>
    <dl>
      <dt>Version</dt><dd>{about.version}</dd>
      <dt>Build</dt>
      <dd>
        {#if about.commit === 'unknown'}
          Unknown (built without git)
        {:else}
          <code>{about.commit_short}</code>{#if about.commit_date}, {when(about.commit_date)}{/if}
          {#if about.commit_subject}<br /><span class="muted">{about.commit_subject}</span>{/if}
        {/if}
      </dd>
      <dt>Project folder</dt><dd><code>{about.project}</code></dd>
      {#if about.source}<dt>Installed from</dt><dd><code>{about.source}</code></dd>{/if}
    </dl>
  </section>

  <section class="card" aria-labelledby="updates-h">
    <div class="head">
      <h2 id="updates-h" class="title-3">Updates</h2>
      {#if about.source && !busy}<button class="btn btn-sm" onclick={runCheck} disabled={checking}><Icon name="arrows-clockwise" />{checking ? 'Checking…' : 'Check again'}</button>{/if}
    </div>

    {#if busy || status.state === 'failed' || (status.state === 'done' && restartedTo)}
      <div class="progress" class:failed={status.state === 'failed'} aria-live="polite">
        <p class="status" class:status-live={status.state === 'done'} class:status-error={status.state === 'failed'}>
          {#if status.state === 'queued'}<Icon name="clock" />Starting the update…
          {:else if status.state === 'running'}<Icon name="download-simple" />{status.step ?? 'Updating'}…
          {:else if status.state === 'restarting'}<Icon name="arrows-clockwise" />Restarting Marquee…
          {:else if status.state === 'done'}<Icon name="check-circle" />Updated
          {:else}<Icon name="warning-circle" />The update didn't finish{/if}
        </p>
        {#if status.message && status.state !== 'running'}<p>{status.message}</p>{/if}
        {#if busy}<p class="muted">You can leave this page; the update carries on. Shows can't start until it's done.</p>{/if}
        {#if status.log}
          <details open={status.state === 'failed'}>
            <summary>Details</summary>
            <pre>{status.log}</pre>
          </details>
        {/if}
        {#if status.state === 'failed'}<button class="btn" onclick={() => update()}>Try again</button>{/if}
      </div>
    {:else if !about.source}
      <p>{about.self_update_reason}</p>
    {:else if checking && !check}
      <p class="muted" aria-live="polite">Checking for updates…</p>
    {:else if checkError}
      <p role="alert">Couldn't check for updates: {checkError}</p>
    {:else if check}
      {#if check.up_to_date && !stale}
        <p class="status status-live"><Icon name="check-circle" /><span>You're running the latest version of <code>{check.upstream}</code></span></p>
      {:else if stale}
        <p>The code on the server is newer than the version running (<code>{check.checkout.slice(0, 7)}</code> vs <code>{about.commit_short}</code>). Rebuild to run it.</p>
      {:else}
        <p class="status"><Icon name="download-simple" /><span>{check.behind} update{check.behind === 1 ? '' : 's'} available on <code>{check.upstream}</code>, latest {when(check.latest.date)}</span></p>
        <ul class="commits">
          {#each check.commits as c (c.commit)}
            <li>
              {#if commitUrl(c.commit)}<a href={commitUrl(c.commit)} target="_blank" rel="noopener"><code>{c.short}</code></a>{:else}<code>{c.short}</code>{/if}
              {c.subject} <span class="muted">{when(c.date)}</span>
            </li>
          {/each}
        </ul>
        {#if check.behind > check.commits.length}<p class="muted">…and {check.behind - check.commits.length} more.</p>{/if}
      {/if}
      {#if check.ahead > 0}<p class="muted">This install also has {check.ahead} change{check.ahead === 1 ? '' : 's'} that aren't on <code>{check.upstream}</code>.</p>{/if}

      {#if !check.up_to_date || stale}
        {#if about.self_update}
          <div class="actions">
            <button class="btn btn-prominent" onclick={() => update(stale)} disabled={live.state === 'playing'}><Icon name="download-simple" />{stale ? 'Rebuild and restart' : 'Update'}</button>
            {#if live.state === 'playing'}<span class="muted">Stop the show first: updating restarts Marquee.</span>{:else}<span class="muted">Takes a few minutes. Marquee restarts at the end.</span>{/if}
          </div>
        {:else}
          <p class="muted">{about.self_update_reason}</p>
          <p class="muted">From a shell on the server: <code>sudo systemctl start marquee-update</code>, or <code>scripts/update.sh</code> and then restart.</p>
        {/if}
        {#if startError}<p role="alert">{startError}</p>{/if}
      {/if}
      <p class="muted small">Checked {when(check.checked_at)}{check.repository ? ' · ' : ''}{#if check.repository}<a href={check.repository} target="_blank" rel="noopener">Repository</a>{/if}</p>
    {/if}
  </section>
{:else}
  <p class="muted">Loading…</p>
{/if}

<style>
  .back { justify-self: start; margin-left: -8px; min-height: 36px; }
  .card { display: grid; gap: 12px; max-width: 760px; }
  .head { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
  dl { display: grid; grid-template-columns: max-content 1fr; gap: 8px 20px; }
  dt { color: var(--ink-2); font-size: .9375rem; }
  dd { overflow-wrap: anywhere; }
  .commits { display: grid; gap: 6px; font-size: .9375rem; }
  .commits code { margin-right: 6px; }
  .actions { gap: 12px; }
  .actions .muted { font-size: .9375rem; }
  .progress { display: grid; gap: 8px; }
  pre { background: var(--stage); color: var(--on-stage); padding: 12px; border-radius: var(--radius-inner); max-height: 18rem; overflow: auto; font: .8125rem/1.4 var(--font-mono); white-space: pre-wrap; }
  .small { font-size: .8125rem; }
</style>
