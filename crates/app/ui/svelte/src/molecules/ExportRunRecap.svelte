<!--
  RedLnx - 2026 - Read the manifesto : https://redlnx.dev
  Agpl3 - © Daniele Di Egidio


                   ▄
                   █   ▄
                  █▀  ▄▀
                ▄██▒▄▄█
               ▄███▄▄███▄▄
     ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
       ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
         ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
            ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
           ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
           ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
          ████▀▀▒▒▒▒▒▀██▄
         ██▀▀       ▒▒▒███
        ▀▀              ▀▀█

     "The old world is dying, and the new world struggles to be born: now is the time of monsters."
     A. Gramsci

-->

<script>
  import { basename } from '../../shared/path.js';
  import Button from '../atoms/Button.svelte';
  import { revealPath } from '../lib/export-bridge.js';

  let { tr, report } = $props();

  const targets = $derived(Array.isArray(report?.targets) ? report.targets : []);
  const failures = $derived(Array.isArray(report?.failures) ? report.failures : []);
  const olderRender = $derived(
    [...new Set(Array.isArray(report?.older_render) ? report.older_render : [])].map((path) => basename(path)),
  );
</script>

<div class="export-recap" role="status">
  <p class="headline" class:warn={report.failed > 0 || report.cancelled}>
    {report.cancelled
      ? tr('post.exportRecapCancelled', { count: report.successful, failed: report.failed })
      : tr('post.exportDialogDone', { count: report.successful, failed: report.failed })}{report.skipped ? tr('post.exportRecapSkipped', { count: report.skipped }) : ''}
    {#if report.master_renders > 0}
      <span class="renders">
        {tr('post.exportRecapRenders', {
          renders: report.master_renders,
          files: report.successful + report.failed,
        })}
      </span>
    {/if}
  </p>

  {#if olderRender.length}
    <details class="older">
      <summary>{tr('post.exportRecapOlderRender', { count: olderRender.length })}</summary>
      <ul class="names">
        {#each olderRender as name, index (index)}
          <li>{name}</li>
        {/each}
      </ul>
    </details>
  {/if}

  {#if targets.length}
    <ul>
      {#each targets as target (target.id)}
        <li>
          <span class="name">{target.name}</span>
          <span class="counts" class:warn={target.failed > 0}>
            {tr('post.exportRecapCounts', { count: target.successful, failed: target.failed })}{target.skipped ? tr('post.exportRecapSkipped', { count: target.skipped }) : ''}
          </span>
          <Button variant="ghost" onclick={() => revealPath(target.directory)}>
            {tr('post.exportRecapOpen')}
          </Button>
        </li>
      {/each}
    </ul>
  {/if}

  {#if failures.length}
    <details>
      <summary>{tr('post.exportRecapFailures', { count: failures.length })}</summary>
      <ul class="failures">
        {#each failures as failure, index (index)}
          <li>{failure}</li>
        {/each}
      </ul>
    </details>
  {/if}
</div>

<style>
  .export-recap {
    display: grid;
    gap: var(--space-2xs);
  }

  .headline {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2xs);
    margin: 0;
    color: var(--success);
    font-size: var(--fs-xs);
  }

  .headline.warn {
    color: var(--warning);
  }

  .renders {
    color: var(--text-muted);
  }

  .older summary {
    color: var(--warning);
  }

  ul {
    display: grid;
    gap: var(--space-3xs);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  ul li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-3xs) var(--space-2xs);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    font-size: var(--fs-2xs);
  }

  .name {
    overflow: hidden;
    color: var(--text);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .counts {
    color: var(--text-muted);
    font-family: var(--mono);
  }

  .counts.warn {
    color: var(--error);
  }

  details {
    font-size: var(--fs-2xs);
  }

  summary {
    color: var(--text-muted);
    cursor: pointer;
  }

  .failures,
  .names {
    gap: var(--space-3xs);
    padding: var(--space-2xs) 0 0;
  }

  .failures li,
  .names li {
    display: block;
    background: none;
    font-family: var(--mono);
    overflow-wrap: anywhere;
  }

  .failures li {
    color: var(--error);
  }
</style>
