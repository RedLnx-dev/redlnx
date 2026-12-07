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
  import AlertMark from '../atoms/AlertMark.svelte';
  import Button from '../atoms/Button.svelte';
  import {
    canRetryBlock,
    dismissSecurityBlock,
    retrySecurityBlock,
    securityBlocks,
    securityFixKey,
  } from '../lib/system-check.svelte.js';

  let { tr } = $props();

  // A read-only sidecar entry is one folder: what stays behind, and where.
  const SIDECAR_FEATURES = new Set(['sidecar', 'metadata']);
  const readOnly = (block) => block.kind === 'read-only' && SIDECAR_FEATURES.has(block.feature);
</script>

{#if securityBlocks.list.length}
  <ul class="blocks" aria-live="polite">
    {#each securityBlocks.list as block (`${block.feature}:${block.kind}:${block.scope ?? ''}`)}
      <li class="block">
        <div class="head">
          <span class="mark"><AlertMark size={14} /></span>
          <strong>{tr(`jobs.security.feature.${block.feature}`)}</strong>
          <span class="kind">{tr(`jobs.security.kind.${block.kind}`)}</span>
        </div>
        {#if securityFixKey(block)}<p class="fix">{tr(securityFixKey(block))}</p>{/if}
        {#if readOnly(block)}
          <p class="fix">{tr(`jobs.security.readOnly.${block.feature}`)}</p>
          <span class="path" title={block.scope}>{block.scope}</span>
        {/if}
        <!-- A file that did not read: the name it was kept under, or left in place. -->
        {#if block.kind === 'unreadable'}
          <p class="fix">{tr(block.scope ? 'jobs.security.setAsideAt' : 'jobs.security.unreadableKept')}</p>
          {#if block.scope}<span class="path" title={block.scope}>{block.scope}</span>{/if}
        {/if}
        <details>
          <summary>{tr('jobs.security.files', { count: block.files.length })}</summary>
          <ul class="files">
            {#each block.files as file (file.path)}
              <li>
                <span class="path" title={file.path}>{file.path}</span>
                <span class="error">{file.error}</span>
              </li>
            {/each}
          </ul>
        </details>
        <div class="actions">
          {#if canRetryBlock(block)}
            <Button variant="primary" size="sm" onclick={() => retrySecurityBlock(block)}>{tr('jobs.security.retry')}</Button>
          {/if}
          <Button variant="ghost" size="sm" onclick={() => dismissSecurityBlock(block)}>{tr('jobs.security.dismiss')}</Button>
        </div>
      </li>
    {/each}
  </ul>
{/if}

<style>
  .blocks {
    display: grid;
    gap: var(--space-sm);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .block {
    display: grid;
    gap: var(--space-xs);
    padding: var(--space-sm);
    border: 1px solid var(--warning);
    border-radius: var(--radius);
    background: var(--bg-subtle);
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-xs);
  }
  .mark {
    color: var(--warning);
  }
  strong {
    color: var(--text-bright);
    font: 600 var(--fs-sm) / 1.3 var(--sans);
  }
  .kind {
    color: var(--warning);
    font: var(--fs-xs) / 1.4 var(--mono);
  }
  .fix {
    margin: 0;
    color: var(--text);
    font: var(--fs-sm) / 1.5 var(--sans);
  }
  summary {
    cursor: pointer;
    color: var(--text-muted);
    font: var(--fs-xs) / 1.4 var(--mono);
  }
  .files {
    display: grid;
    gap: var(--space-3xs);
    max-height: 12rem;
    margin: var(--space-xs) 0 0;
    padding: 0;
    overflow: auto;
    list-style: none;
  }
  .files li {
    display: grid;
    min-width: 0;
  }
  .path {
    overflow: hidden;
    color: var(--text);
    font: var(--fs-2xs) / 1.4 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .error {
    color: var(--text-muted);
    font: var(--fs-2xs) / 1.4 var(--mono);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-xs);
  }
</style>
