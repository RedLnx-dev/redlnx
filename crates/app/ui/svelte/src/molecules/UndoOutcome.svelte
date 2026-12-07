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
  let { report, t } = $props();
</script>

{#if report}
  <section class="undo-outcome" role="status">
    <p class:warning={report.partial}>
      {t(report.partial ? 'post.batchUndoPartial' : 'post.batchUndoComplete', {
        restored: report.restored,
        skipped: report.skipped.length,
      })}
    </p>
    {#if report.skipped.length}
      <details open>
        <summary>{t('post.batchUndoSkipped', { count: report.skipped.length })}</summary>
        <ul>
          {#each report.skipped as entry}
            <li>{entry.photo}: {entry.reason || t(`post.rollbackSkip${entry.code}`)}</li>
          {/each}
        </ul>
      </details>
    {/if}
    {#if report.warnings.length}
      <details open>
        <summary>{t('post.batchUndoOverwritten', { count: report.warnings.length })}</summary>
        <ul>{#each report.warnings as warning}<li>{warning}</li>{/each}</ul>
      </details>
    {/if}
  </section>
{/if}

<style>
  .undo-outcome {
    padding: var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-subtle);
    color: var(--text);
    font-size: var(--fs-xs);
  }
  p { margin: 0 0 var(--space-2xs); }
  .warning { color: var(--warning); }
  details { margin-top: var(--space-2xs); }
  summary { cursor: pointer; }
  ul { margin: 0; padding: var(--space-2xs) 0 0 var(--space-md); overflow-wrap: anywhere; }
</style>
