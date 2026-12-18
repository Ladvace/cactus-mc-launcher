<script lang="ts">
  import { fly } from "svelte/transition";
  import { quintOut } from "svelte/easing";
  import { settingsStore } from "#lib/stores/settings.svelte";
  import { accountsStore } from "#lib/stores/accounts.svelte";
  import { THEME_PRESETS, type ThemePreset } from "#lib/themes";
  import { backgroundCss, animClass } from "#lib/background";
  import { ui } from "#lib/stores/ui.svelte";
  import { writeJson } from "#lib/storage";
  import { copyText } from "#lib/clipboard";
  import { t } from "#lib/i18n";
  import LanguageSelect from "./LanguageSelect.svelte";
  import { LINKS } from "#lib/links";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import Icon from "./Icon.svelte";

  let { onDone }: { onDone: () => void } = $props();

  const STEPS = 5;
  let step = $state(0);
  let dir = $state(1);
  let username = $state(settingsStore.settings.offlineUsername || "Player");

  const currentBg = $derived(settingsStore.settings.background ?? "");

  function next() {
    if (step < STEPS - 1) {
      dir = 1;
      step++;
    }
  }
  function back() {
    if (step > 0) {
      dir = -1;
      step--;
    }
  }

  function applyTheme(preset: ThemePreset) {
    settingsStore.save({
      ...settingsStore.settings,
      background: preset.bg,
      decorTheme: preset.decor ?? "",
    });
  }

  async function finish(createInstance: boolean) {
    await settingsStore.save({
      ...settingsStore.settings,
      offlineUsername: username.trim() || "Player",
    });
    writeJson("cactus:onboarded", true);
    onDone();
    if (createInstance) ui.openCreateInstance();
  }

  function onKey(event: KeyboardEvent) {
    if (event.key === "Enter" && step === 0) next();
  }

  const copyCode = (code: string) => copyText(code, t("onboarding.codeCopied"));
</script>

<svelte:window onkeydown={onKey} />

<div class="onboard" transition:fly={{ y: 12, duration: 260 }}>
  <div class="glow"></div>

  <div class="lang-corner">
    <LanguageSelect />
  </div>

  <button class="skip" onclick={() => finish(false)}>{t("common.skip")}</button>

  <div data-puzzle="container" class="card">
    {#key step}
      <div
        class="step"
        in:fly={{ x: dir * 32, duration: 260, easing: quintOut, opacity: 0 }}
      >
        {#if step === 0}
          <img class="mascot" src="/empty-cactus.png" alt="" />
          <h1>{t("onboarding.welcome")} <span class="brand">Cactus&nbsp;Launcher</span></h1>
          <p class="lead">
            {t("onboarding.welcomeLead")}
          </p>
          <button class="btn primary lg" onclick={next}>
            {t("onboarding.getStarted")} <Icon name="play" size={15} />
          </button>
        {:else if step === 1}
          <span class="eyebrow">{t("onboarding.yourPlayer")}</span>
          <h1>{t("onboarding.signInToPlay")}</h1>
          {#if accountsStore.active}
            <p class="lead">
              {t("onboarding.signedInAs")} <strong>{accountsStore.active.username}</strong>. {t("onboarding.readyOnline")}
            </p>
          {:else if accountsStore.deviceCode}
            <p class="lead">{t("onboarding.enterCode")}</p>
            <div class="code-row">
              <button class="code" title={t("onboarding.copy")} onclick={() => copyCode(accountsStore.deviceCode!.userCode)}>
                {accountsStore.deviceCode.userCode}
              </button>
              <button class="btn ghost sm" onclick={() => openUrl(accountsStore.deviceCode!.verificationUri)}>
                {t("onboarding.openLink")}
              </button>
            </div>
            <p class="status">
              <span class="spinner"></span>
              {accountsStore.deviceCode.status === "authorizing"
                ? t("onboarding.signingIn")
                : t("onboarding.waitingAuth")}
            </p>
            {#if accountsStore.deviceCode.status !== "authorizing"}
              <button class="btn ghost sm" onclick={() => accountsStore.cancelLogin()}>
                {t("common.cancel")}
              </button>
            {/if}
          {:else}
            {#if accountsStore.microsoftConfigured}
              <p class="lead">{t("onboarding.msLead")}</p>
              <button class="btn primary lg" onclick={() => accountsStore.login()}>
                <Icon name="user" size={15} /> {t("onboarding.signInMicrosoft")}
              </button>
              <div class="divider"><span>{t("onboarding.orPlayOffline")}</span></div>
            {:else}
              <p class="lead">{t("onboarding.offlineLead")}</p>
            {/if}
            <input
              class="name-input"
              placeholder="Player"
              maxlength="24"
              bind:value={username}
              onkeydown={(event) => event.key === "Enter" && next()}
            />
          {/if}
          <div class="nav">
            <button class="btn ghost" onclick={back}>{t("common.back")}</button>
            <button class="btn primary" onclick={next}>{t("common.continue")}</button>
          </div>
        {:else if step === 2}
          <span class="eyebrow">{t("onboarding.makeItYours")}</span>
          <h1>{t("onboarding.pickLook")}</h1>
          <p class="lead">{t("onboarding.pickLookLead")}</p>
          <div class="themes">
            {#each THEME_PRESETS as preset (preset.name)}
              <button
                class="theme"
                class:on={currentBg === preset.bg}
                title={preset.name}
                onclick={() => applyTheme(preset)}
              >
                <span
                  class="swatch {animClass(preset.bg)}"
                  style={animClass(preset.bg) ? "" : `background: ${backgroundCss(preset.bg)};`}
                ></span>
                <span class="theme-name">{preset.name}</span>
              </button>
            {/each}
          </div>
          <div class="nav">
            <button class="btn ghost" onclick={back}>{t("common.back")}</button>
            <button class="btn primary" onclick={next}>{t("common.continue")}</button>
          </div>
        {:else if step === 3}
          <img class="illustration" src="/no-ads.png" alt="" />
          <h1>{t("onboarding.noAdsTitle")}</h1>
          <p class="lead">
            {t("onboarding.noAdsLead")}
          </p>
          <div class="nav">
            <button class="btn ghost" onclick={back}>{t("common.back")}</button>
            <button class="btn primary" onclick={next}>{t("common.continue")}</button>
          </div>
        {:else}
          <img class="mascot" src="/empty-cactus.png" alt="" />
          <h1>{t("onboarding.allSet", { name: username.trim() ? `, ${username.trim()}` : "" })}</h1>
          <p class="lead">
            {t("onboarding.allSetLead")}
          </p>
          <div class="finish">
            <button class="btn primary lg" onclick={() => finish(true)}>
              <Icon name="plus" size={15} /> {t("onboarding.createFirstInstance")}
            </button>
            <button class="btn ghost" onclick={() => finish(false)}>
              {t("onboarding.exploreOwn")}
            </button>
          </div>
          <div class="socials">
            {#if LINKS.discord}
              <button class="social" onclick={() => openUrl(LINKS.discord)}>
                <Icon name="users" size={13} /> {t("onboarding.joinDiscord")}
              </button>
            {/if}
            {#if LINKS.github}
              <button class="social" onclick={() => openUrl(LINKS.github)}>
                ★ {t("onboarding.starGithub")}
              </button>
            {/if}
          </div>
          <p class="tip">
            {t("onboarding.enableExtrasTip")}
          </p>
        {/if}
      </div>
    {/key}

    <div class="dots">
      {#each Array(STEPS) as _, index (index)}
        <span class="dot" class:on={index === step} class:done={index < step}></span>
      {/each}
    </div>
  </div>
</div>

<style>
  .onboard {
    position: fixed;
    inset: 0;
    z-index: 950;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
    background:
      radial-gradient(120% 120% at 50% 0%, color-mix(in srgb, var(--accent) 22%, transparent), transparent 60%),
      var(--bg-app);
    overflow: hidden;
  }
  .glow {
    position: absolute;
    width: 640px;
    height: 640px;
    border-radius: 50%;
    background: radial-gradient(circle, color-mix(in srgb, var(--accent) 30%, transparent), transparent 70%);
    filter: blur(40px);
    opacity: 0.6;
    animation: drift 12s ease-in-out infinite;
    pointer-events: none;
  }
  @keyframes drift {
    0%, 100% { transform: translate(-10%, -8%) scale(1); }
    50% { transform: translate(10%, 6%) scale(1.1); }
  }
  .skip {
    position: absolute;
    top: 22px;
    right: 24px;
    background: none;
    border: none;
    color: var(--text-muted);
    cursor: pointer;
    font-size: 13px;
    z-index: 2;
  }
  .skip:hover {
    color: var(--text);
  }
  .lang-corner {
    position: absolute;
    top: 18px;
    left: 24px;
    z-index: 3;
  }
  .card {
    position: relative;
    z-index: 1;
    width: min(560px, 100%);
    height: 500px;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    padding: 32px 40px 22px;
    background: var(--bg-card);
    border: 2px solid var(--border);
    box-shadow:
      inset 2px 2px 0 rgba(255, 255, 255, 0.04),
      inset -2px -2px 0 rgba(0, 0, 0, 0.3),
      0 24px 60px rgba(0, 0, 0, 0.45);
  }
  .step {
    flex: 1;
    min-height: 0;
    width: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 14px;
  }
  .mascot {
    width: 150px;
    max-width: 52%;
    height: auto;
    image-rendering: pixelated;
    filter: drop-shadow(0 10px 18px rgba(0, 0, 0, 0.4));
    -webkit-user-drag: none;
  }
  .illustration {
    width: 230px;
    max-width: 66%;
    height: auto;
    filter: drop-shadow(0 12px 22px rgba(0, 0, 0, 0.45));
    -webkit-user-drag: none;
  }
  h1 {
    font-size: 24px;
    line-height: 1.2;
    margin: 0;
  }
  .brand {
    color: var(--accent);
    font-family: var(--font-pixel);
  }
  .eyebrow {
    font-family: var(--font-pixel);
    font-size: 10px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--accent);
  }
  .lead {
    margin: 0;
    max-width: 42ch;
    color: var(--text-secondary);
    font-size: 14px;
    line-height: 1.6;
  }
  .btn.lg {
    padding: 12px 22px;
    font-size: 15px;
    margin-top: 8px;
  }
  .name-input {
    width: min(320px, 100%);
    margin-top: 4px;
    padding: 12px 14px;
    text-align: center;
    font-size: 18px;
    font-family: var(--font-pixel);
    color: var(--text);
    background: var(--bg-input);
    border: 2px solid var(--border);
    box-shadow: inset 2px 2px 0 rgba(0, 0, 0, 0.3);
  }
  .name-input:focus {
    outline: none;
    border-color: var(--accent);
  }
  .divider {
    display: flex;
    align-items: center;
    gap: 10px;
    width: min(320px, 100%);
    color: var(--text-muted);
    font-size: 11.5px;
  }
  .divider::before,
  .divider::after {
    content: "";
    flex: 1;
    height: 1px;
    background: var(--border);
  }
  .code-row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .code {
    font-family: var(--font-pixel);
    font-size: 24px;
    letter-spacing: 0.12em;
    color: var(--accent);
    background: var(--bg-input);
    border: 2px solid var(--border);
    box-shadow: inset 2px 2px 0 rgba(0, 0, 0, 0.3);
    padding: 8px 16px;
    cursor: pointer;
    user-select: all;
  }
  .code:hover {
    border-color: var(--accent);
  }
  .status {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    font-size: 12.5px;
    color: var(--text-secondary);
  }
  .spinner {
    width: 13px;
    height: 13px;
    border: 2px solid rgba(255, 255, 255, 0.2);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 0.7s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .themes {
    display: grid;
    grid-template-columns: repeat(5, 62px);
    justify-content: center;
    gap: 8px;
  }
  .theme {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 5px;
    padding: 3px;
    background: none;
    border: 2px solid transparent;
    cursor: pointer;
  }
  .theme.on {
    border-color: var(--accent);
  }
  .swatch {
    width: 52px;
    height: 52px;
    border: 2px solid var(--border);
  }
  .theme-name {
    font-size: 10px;
    white-space: nowrap;
    color: var(--text-secondary);
  }
  .theme.on .theme-name {
    color: var(--accent);
  }
  .nav,
  .finish {
    display: flex;
    gap: 10px;
    margin-top: 10px;
  }
  .finish {
    flex-direction: column;
    align-items: center;
    width: 100%;
  }
  .socials {
    display: flex;
    gap: 10px;
    margin-top: 6px;
  }
  .tip {
    margin: 2px 0 0;
    font-size: 11px;
    color: var(--text-muted);
  }
  .social {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 12px;
    background: var(--bg-input);
    border: 2px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 12px;
    cursor: pointer;
    transition: border-color 0.12s, color 0.12s;
  }
  .social:hover {
    border-color: var(--accent);
    color: var(--accent);
  }
  .dots {
    display: flex;
    gap: 8px;
    margin-top: 14px;
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--border);
    transition: background 0.2s, width 0.2s;
  }
  .dot.done {
    background: color-mix(in srgb, var(--accent) 55%, transparent);
  }
  .dot.on {
    width: 22px;
    border-radius: 4px;
    background: var(--accent);
  }
</style>
