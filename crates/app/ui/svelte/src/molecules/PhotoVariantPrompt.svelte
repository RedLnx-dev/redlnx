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
  import Button from '../atoms/Button.svelte';
  import Input from '../atoms/Input.svelte';
  import EditDialog from './EditDialog.svelte';
  import { manualEditStore } from '../lib/store-bridge.js';
  import { t } from '../lib/i18n.js';
  import {
    adoptVariantPhoto,
    closeVariantPrompt,
    commitVariantPrompt,
    deleteActiveVariant,
    refreshVariants,
    variantPromptLabel,
    variantState,
  } from '../lib/photo-variants.svelte.js';

  const variants = $derived($manualEditStore.photoVariants || []);
  const active = $derived(
    variants.find((variant) => variant.variantId === $manualEditStore.activeVariantId) || null,
  );

  const promptTitle = $derived(
    variantState.mode
      ? t(`manualEdit.variants.${variantState.mode === 'create' ? 'new' : variantState.mode}`)
      : '',
  );
  const promptKicker = $derived(
    active?.kind === 'master' ? t('manualEdit.variants.master') : active?.label || '',
  );

  function onSubmit(event) {
    event.preventDefault();
    void commitVariantPrompt();
  }

  $effect(() => {
    if (!adoptVariantPhoto($manualEditStore.photoPath)) return;
    void refreshVariants();
  });
</script>

<EditDialog
  open={Boolean(variantState.mode)}
  compact
  title={promptTitle}
  kicker={promptKicker}
  onclose={closeVariantPrompt}
>
  {#if variantState.mode === 'delete'}
    <p class="variant-warning">{t('manualEdit.variants.confirmDelete')}</p>
  {:else}
    <form onsubmit={onSubmit}>
      <Input
        bind:value={variantState.name}
        label={t('manualEdit.variants.name')}
        placeholder={variantState.mode === 'rename' ? undefined : t('manualEdit.variants.defaultName')}
        disabled={variantState.busy}
        autofocus
      />
    </form>
  {/if}
  {#snippet footer()}
    <Button size="sm" variant="ghost" disabled={variantState.busy} onclick={closeVariantPrompt}>
      {t('manualEdit.variants.cancel')}
    </Button>
    {#if variantState.mode === 'delete'}
      <Button
        size="sm"
        variant="danger"
        disabled={variantState.busy}
        onclick={() => void deleteActiveVariant()}
      >
        {t('manualEdit.variants.delete')}
      </Button>
    {:else}
      <Button
        size="sm"
        variant="primary"
        disabled={variantState.busy || !variantPromptLabel()}
        onclick={onSubmit}
      >
        {t('manualEdit.variants.confirm')}
      </Button>
    {/if}
  {/snippet}
</EditDialog>

<style>
  .variant-warning {
    margin: 0;
    color: var(--text);
    font-size: var(--fs-xs);
  }
</style>
