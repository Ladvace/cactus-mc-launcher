<script lang="ts">
  import { browser } from "$app/env";
  import { page } from "$app/state";
  import { goto } from "$app/navigation";
  import Icon from "./Icon.svelte";
  import InstanceIcon from "./InstanceIcon.svelte";
  import { instancesStore } from "#lib/stores/instances.svelte";
  import { installStore, toPct } from "#lib/stores/install.svelte";
  import { launchStore } from "#lib/stores/launch.svelte";
  import { accountsStore } from "#lib/stores/accounts.svelte";
  import { settingsStore } from "#lib/stores/settings.svelte";
  import { groupCovers } from "#lib/stores/groupCovers.svelte";
  import { skinFace } from "#lib/skin";
  import { ui } from "#lib/stores/ui.svelte";
  import { DECOR_THEMES } from "#lib/themes";
  import { t } from "#lib/i18n";
  import type { Instance } from "#lib/types";

  interface Props {
    onCreate: () => void;
  }
  let { onCreate }: Props = $props();

  const pos = $derived(settingsStore.settings.dockPosition ?? "bottom");
  const horizontal = $derived(pos === "top" || pos === "bottom");
  const magnify = $derived(
    (settingsStore.settings.dockMagnify ?? true) && !settingsStore.settings.reduceMotion
  );
  const peek = $derived(
    DECOR_THEMES.find((decorTheme) => decorTheme.id === (settingsStore.settings.decorTheme ?? ""))?.peek
  );

  const path = $derived(page.url.pathname);

  let winH = $state(browser ? window.innerHeight : 900);

  type Entry =
    | { kind: "instance"; instance: Instance }
    | { kind: "folder"; name: string; instances: Instance[] };

  const dockEntries = $derived.by<Entry[]>(() => {
    const groups = new Map<string, Instance[]>();
    const list: Entry[] = [];
    for (const instance of instancesStore.instances) {
      if (instance.group) {
        (groups.get(instance.group) ?? groups.set(instance.group, []).get(instance.group)!).push(instance);
      } else {
        list.push({ kind: "instance", instance });
      }
    }
    for (const [name, instances] of [...groups.entries()].sort((a, b) => a[0].localeCompare(b[0]))) {
      list.push({ kind: "folder", name, instances });
    }
    return list;
  });

  const cap = $derived.by(() => {
    if (horizontal) return 7;
    const chrome = 52;
    const perTile = 56;
    const fixed = 6 * perTile + 2 * 14;
    const slots = Math.max(1, Math.min(7, Math.floor((winH - chrome - fixed) / perTile)));
    const total = dockEntries.length;
    return total <= slots ? slots : Math.max(1, slots - 1);
  });
  const pinned = $derived(dockEntries.slice(0, cap));
  const overflow = $derived(Math.max(0, dockEntries.length - cap));
  const overflowList = $derived(dockEntries.slice(cap));

  let overflowMenu = $state<string | null>(null);
  $effect(() => {
    if (overflow === 0) overflowMenu = null;
  });
  function toggleOverflow(event: MouseEvent) {
    if (overflowMenu) {
      overflowMenu = null;
      return;
    }
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    const centerX = rect.left + rect.width / 2;
    const centerY = rect.top + rect.height / 2;
    const gap = 10;
    if (pos === "bottom")
      overflowMenu = `left:${centerX}px; bottom:${window.innerHeight - rect.top + gap}px; transform:translateX(-50%);`;
    else if (pos === "top")
      overflowMenu = `left:${centerX}px; top:${rect.bottom + gap}px; transform:translateX(-50%);`;
    else if (pos === "left")
      overflowMenu = `left:${rect.right + gap}px; top:${centerY}px; transform:translateY(-50%);`;
    else
      overflowMenu = `right:${window.innerWidth - rect.left + gap}px; top:${centerY}px; transform:translateY(-50%);`;
  }

  type Item =
    | { kind: "nav"; href: string; icon: string; label: string }
    | { kind: "sep" }
    | { kind: "instance"; instance: Instance; label: string }
    | { kind: "folder"; name: string; instances: Instance[]; label: string }
    | { kind: "overflow"; count: number; label: string }
    | { kind: "downloads"; pct: number | null; targetId: string | null; label: string }
    | { kind: "add"; label: string }
    | { kind: "settings"; href: string; label: string }
    | { kind: "account"; label: string };

  const pinnedHasId = (id: string) =>
    pinned.some(
      (entry) =>
        (entry.kind === "instance" && entry.instance.id === id) ||
        (entry.kind === "folder" && entry.instances.some((inst) => inst.id === id))
    );
  const activeUnpinned = $derived(
    Object.keys(installStore.progress).filter((id) => !pinnedHasId(id))
  );
  const dlId = $derived(activeUnpinned[0] ?? null);
  const showDownloads = $derived(installStore.starting > 0 || activeUnpinned.length > 0);
  const pending = $derived(installStore.pending);
  const dlPct = $derived(
    dlId
      ? installStore.pct(dlId)
      : pending
        ? toPct(pending.current, pending.total)
        : null
  );
  const dlLabel = $derived(
    dlId
      ? installStore.progressFor(dlId)?.message ?? installStore.overallMessage()
      : pending?.message ?? installStore.overallMessage()
  );

  const items = $derived<Item[]>([
    { kind: "nav", href: "/", icon: "home", label: t("nav.home") },
    { kind: "nav", href: "/browse", icon: "compass", label: t("nav.browse") },
    { kind: "nav", href: "/servers", icon: "globe", label: t("nav.servers") },
    { kind: "nav", href: "/share", icon: "users", label: t("nav.community") },
    { kind: "sep" },
    ...pinned.map((entry): Item =>
      entry.kind === "folder"
        ? { kind: "folder", name: entry.name, instances: entry.instances, label: entry.name }
        : { kind: "instance", instance: entry.instance, label: entry.instance.name }
    ),
    ...(overflow > 0
      ? [
          {
            kind: "overflow" as const,
            count: overflow,
            label: t("dock.moreOnHome", { count: overflow }),
          },
        ]
      : []),
    ...(showDownloads
      ? [
          {
            kind: "downloads" as const,
            pct: dlPct,
            targetId: dlId,
            label: dlLabel,
          },
        ]
      : []),
    { kind: "add", label: t("dock.newInstance") },
    { kind: "sep" },
    { kind: "settings", href: "/settings", label: t("nav.settings") },
    { kind: "account", label: accountsStore.activeName },
  ]);

  const ITEM = 48;
  const SEP = 6;
  const GAP = 8;
  const PAD = 14;
  const MAX = 1.28;
  const RANGE = 100;

  const centers = $derived.by(() => {
    let cx = 0;
    const positions: number[] = [];
    for (const item of items) {
      const width = item.kind === "sep" ? SEP : ITEM;
      positions.push(cx + width / 2);
      cx += width + GAP;
    }
    return positions;
  });

  let dockEl = $state<HTMLElement>();
  let dockStart = 0;
  let scales = $state<number[]>([]);
  let mouseX = 0;
  let mouseY = 0;
  let inside = false;
  let rafId = 0;

  function apply() {
    rafId = 0;
    if (!inside) return;
    if (!magnify) {
      if (scales.length) scales = [];
      return;
    }
    const base = dockStart + PAD;
    const pointer = horizontal ? mouseX : mouseY;
    scales = centers.map((center) => {
      const distance = Math.abs(pointer - (base + center));
      return distance > RANGE ? 1 : 1 + (MAX - 1) * (1 - distance / RANGE);
    });
  }
  function onEnter() {
    if (dockEl) {
      const rect = dockEl.getBoundingClientRect();
      dockStart = horizontal ? rect.left : rect.top;
    }
    inside = true;
  }
  function onMove(event: MouseEvent) {
    mouseX = event.clientX;
    mouseY = event.clientY;
    if (!rafId) rafId = requestAnimationFrame(apply);
  }
  function reset() {
    inside = false;
    if (rafId) {
      cancelAnimationFrame(rafId);
      rafId = 0;
    }
    scales = [];
  }

  function isActive(href: string) {
    return href === "/" ? path === "/" : path.startsWith(href);
  }
  function activate(item: Item, event: MouseEvent) {
    if (item.kind === "nav" || item.kind === "settings") goto(item.href);
    else if (item.kind === "instance") goto(`/instance/${item.instance.id}`);
    else if (item.kind === "folder") ui.openFolder(item.name);
    else if (item.kind === "overflow") toggleOverflow(event);
    else if (item.kind === "downloads") {
      if (item.targetId) goto(`/instance/${item.targetId}`);
    } else if (item.kind === "add") onCreate();
    else if (item.kind === "account") ui.openAccounts();
  }

  function openOverflowInstance(id: string) {
    overflowMenu = null;
    goto(`/instance/${id}`);
  }
  function openOverflowFolder(name: string) {
    overflowMenu = null;
    ui.openFolder(name);
  }
</script>

<div class="dock-wrap" data-pos={pos}>
  <div data-puzzle="container"
    class="dock"
    bind:this={dockEl}
    role="toolbar"
    tabindex="-1"
    aria-label={t("dock.ariaNav")}
    onmouseenter={onEnter}
    onmousemove={onMove}
    onmouseleave={reset}
  >
    {#each items as item, index (index)}
      {#if item.kind === "sep"}
        <div class="dock-sep"></div>
      {:else}
        {@const active =
          (item.kind === "nav" || item.kind === "settings") &&
          isActive(item.href)}
        {@const activeInstance =
          item.kind === "instance" && path === `/instance/${item.instance.id}`}
        {@const running =
          item.kind === "instance" && launchStore.isRunning(item.instance.id)}
        {@const preparing =
          item.kind === "instance" && launchStore.isBusy(item.instance.id) && !running}
        <button
          data-puzzle
          class="dock-item"
          class:active={active || activeInstance}
          class:running
          style="--s:{scales[index] ?? 1}"
          onclick={(event) => activate(item, event)}
          aria-label={item.label}
        >
          <span class="tip">{item.label}</span>
          <span class="glyph">
            {#if item.kind === "nav" || item.kind === "settings"}
              <Icon
                name={item.kind === "settings" ? "settings" : item.icon}
                size={24}
              />
            {:else if item.kind === "overflow"}
              <span class="overflow">+{item.count}</span>
            {:else if item.kind === "downloads"}
              <span class="dl-glyph">
                <span class="dock-spinner"></span>
                {#if item.pct !== null}<span class="dock-pct">{item.pct}%</span>{/if}
              </span>
            {:else if item.kind === "add"}
              <Icon name="plus" size={24} />
            {:else if item.kind === "folder"}
              {@const cover = groupCovers.get(item.name)}
              {#if cover}
                <img class="folder-cover" src={cover} alt="" />
              {:else}
                <Icon name="folder" size={24} />
              {/if}
              <span class="kind-badge folder-count">{item.instances.length}</span>
            {:else if item.kind === "instance"}
              <InstanceIcon instance={item.instance} size={44} />
              {#if item.instance.kind === "server"}
                <span class="kind-badge" title={t("dock.dedicatedServer")}>S</span>
              {/if}
              {#if running}
                <span class="run-dot" title={t("dock.running")}></span>
              {:else if preparing}
                <span class="run-dot preparing" title={t("dock.preparing")}></span>
              {/if}
              {#if installStore.isInstalling(item.instance.id)}
                <span class="dock-dl">
                  <span class="dock-spinner"></span>
                  {#if installStore.pct(item.instance.id) !== null}
                    <span class="dock-pct">{installStore.pct(item.instance.id)}%</span>
                  {/if}
                </span>
              {/if}
            {:else if item.kind === "account"}
              {#if accountsStore.active}
                <img
                  class="acc"
                  src={skinFace(accountsStore.active.uuid, 44)}
                  alt={item.label}
                />
              {:else}
                <Icon name="user" size={24} />
              {/if}
            {/if}
          </span>
          {#if item.kind === "nav" && item.href === "/share"}
            <span class="beta-badge">beta</span>
          {/if}
          {#if active || activeInstance}<span class="dot"></span>{/if}
        </button>
      {/if}
    {/each}
    {#if peek}
      <img class="dock-peek" src={peek} alt="" />
    {/if}
  </div>
</div>

<svelte:window
  onkeydown={(event) => event.key === "Escape" && (overflowMenu = null)}
  onresize={() => {
    winH = window.innerHeight;
    overflowMenu = null;
  }}
/>

{#if overflowMenu}
  <button class="ov-backdrop" aria-label={t("dock.closeMenu")} onclick={() => (overflowMenu = null)}></button>
  <div data-puzzle="container" class="ov-menu" style={overflowMenu}>
    {#each overflowList as entry (entry.kind === "folder" ? `folder:${entry.name}` : entry.instance.id)}
      {#if entry.kind === "folder"}
        <button class="ov-item" onclick={() => openOverflowFolder(entry.name)}>
          <span class="ov-folder"><Icon name="folder" size={18} /></span>
          <span class="ov-name">{entry.name}</span>
          <span class="ov-count">{entry.instances.length}</span>
        </button>
      {:else}
        <button class="ov-item" onclick={() => openOverflowInstance(entry.instance.id)}>
          <InstanceIcon instance={entry.instance} size={24} />
          <span class="ov-name">{entry.instance.name}</span>
        </button>
      {/if}
    {/each}
  </div>
{/if}

<style>
  .dock-wrap {
    position: fixed;
    display: flex;
    pointer-events: none;
    z-index: 50;
  }
  .dock-wrap[data-pos="bottom"] {
    left: 0;
    right: 0;
    bottom: 14px;
    justify-content: center;
  }
  .dock-wrap[data-pos="top"] {
    left: 0;
    right: 0;
    top: 14px;
    justify-content: center;
  }
  .dock-wrap[data-pos="left"] {
    top: 0;
    bottom: 0;
    left: 14px;
    align-items: center;
  }
  .dock-wrap[data-pos="right"] {
    top: 0;
    bottom: 0;
    right: 14px;
    align-items: center;
  }
  .dock {
    position: relative;
    pointer-events: auto;
    display: flex;
    align-items: flex-end;
    gap: 8px;
    padding: 8px 12px;
    overflow: visible;
    background: color-mix(in srgb, var(--bg-raised) 92%, transparent);
    border: 2px solid var(--border);
    box-shadow: 0 8px 30px rgba(0, 0, 0, 0.5),
      inset 2px 2px 0 rgba(255, 255, 255, 0.05),
      inset -2px -2px 0 rgba(0, 0, 0, 0.3);
    backdrop-filter: blur(8px);
  }
  [data-pos="top"] .dock {
    align-items: flex-start;
  }
  [data-pos="left"] .dock,
  [data-pos="right"] .dock {
    flex-direction: column;
    padding: 12px 8px;
  }
  [data-pos="left"] .dock {
    align-items: flex-start;
  }
  [data-pos="right"] .dock {
    align-items: flex-end;
  }
  .dock-sep {
    width: 2px;
    align-self: stretch;
    margin: 4px 2px;
    background: var(--border);
  }
  .dock-peek {
    position: absolute;
    width: 40px;
    height: auto;
    pointer-events: none;
    filter: drop-shadow(0 2px 4px rgba(0, 0, 0, 0.45));
  }
  [data-pos="bottom"] .dock-peek {
    bottom: calc(100% - 14px);
    right: 14px;
  }
  [data-pos="top"] .dock-peek {
    top: calc(100% - 14px);
    right: 14px;
  }
  [data-pos="left"] .dock-peek {
    left: calc(100% - 14px);
    top: 10px;
  }
  [data-pos="right"] .dock-peek {
    right: calc(100% - 14px);
    top: 10px;
  }
  [data-pos="left"] .dock-sep,
  [data-pos="right"] .dock-sep {
    width: auto;
    height: 2px;
    margin: 2px 4px;
  }
  .dock-item {
    --s: 1;
    position: relative;
    width: 48px;
    height: 48px;
    padding: 0;
    flex-shrink: 0;
    border: 2px solid transparent;
    border-radius: 0;
    background: transparent;
    --pz-fill: var(--bg-card);
    --pz-edge: var(--border-subtle);
    --pz-edge-w: 2px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    transform: scale(var(--s));
    transform-origin: bottom center;
    margin: 0 calc((var(--s) - 1) * 24px);
    will-change: transform, margin;
    box-shadow: inset 2px 2px 0 rgba(255, 255, 255, 0.05),
      inset -2px -2px 0 rgba(0, 0, 0, 0.28);
    transition: transform 0.18s ease, margin 0.18s ease, border-color 0.12s,
      color 0.12s;
  }
  [data-pos="top"] .dock-item {
    transform-origin: top center;
  }
  [data-pos="left"] .dock-item {
    transform-origin: left center;
    margin: calc((var(--s) - 1) * 24px) 0;
  }
  [data-pos="right"] .dock-item {
    transform-origin: right center;
    margin: calc((var(--s) - 1) * 24px) 0;
  }
  .dock-item:hover {
    color: var(--text);
    --pz-edge: var(--accent);
  }
  .dock-item.active {
    color: var(--accent);
    --pz-edge: var(--border);
  }
  .dock-item.running {
    --pz-edge: var(--success);
  }
  .run-dot {
    position: absolute;
    top: 2px;
    right: 2px;
    z-index: 3;
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: var(--success);
    border: 2px solid var(--bg-card);
    box-shadow: 0 0 6px color-mix(in srgb, var(--success) 90%, transparent);
    pointer-events: none;
  }
  .run-dot.preparing {
    background: var(--accent);
    box-shadow: 0 0 6px var(--accent);
    animation: run-pulse 1s ease-in-out infinite;
  }
  @keyframes run-pulse {
    50% {
      opacity: 0.35;
    }
  }
  .glyph {
    width: 44px;
    height: 44px;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .glyph :global(.icon-img),
  .glyph :global(.icon-fallback) {
    border: none;
  }
  .acc {
    width: 44px;
    height: 44px;
    object-fit: cover;
    image-rendering: pixelated;
  }
  .kind-badge {
    position: absolute;
    top: 2px;
    left: 2px;
    z-index: 3;
    padding: 1px 3px;
    font-family: var(--font-pixel);
    font-size: 8px;
    line-height: 1;
    color: var(--bg-app);
    background: var(--accent);
    pointer-events: none;
  }
  .folder-count {
    top: auto;
    left: auto;
    bottom: 2px;
    right: 2px;
  }
  .folder-cover {
    width: 44px;
    height: 44px;
    object-fit: cover;
    image-rendering: pixelated;
  }
  .beta-badge {
    position: absolute;
    top: -5px;
    right: -5px;
    z-index: 4;
    padding: 1px 4px;
    font-family: var(--font-pixel);
    font-size: 8px;
    line-height: 1;
    letter-spacing: 0.02em;
    color: var(--accent-contrast);
    background: var(--accent);
    border: 1px solid var(--bg-app);
    pointer-events: none;
  }
  .overflow {
    font-family: var(--font-pixel);
    font-size: 15px;
    font-weight: 700;
    color: var(--text-secondary);
  }
  .dock-item:hover .overflow {
    color: var(--accent);
  }
  .ov-backdrop {
    position: fixed;
    inset: 0;
    z-index: 55;
    background: transparent;
    border: none;
    padding: 0;
    cursor: default;
  }
  .ov-menu {
    position: fixed;
    z-index: 56;
    max-height: 320px;
    overflow-y: auto;
    min-width: 200px;
    padding: 6px;
    display: flex;
    flex-direction: column;
    gap: 2px;
    background: var(--bg-raised);
    border: 2px solid var(--border);
    box-shadow: 0 12px 30px rgba(0, 0, 0, 0.5);
  }
  .ov-item {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 8px;
    background: transparent;
    border: none;
    color: var(--text-secondary);
    text-align: left;
  }
  .ov-item:hover {
    background: var(--bg-hover);
    color: var(--text);
  }
  .ov-name {
    font-size: 13px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ov-folder {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    color: var(--text-muted);
  }
  .ov-count {
    margin-left: auto;
    padding-left: 8px;
    font-size: 11px;
    color: var(--text-muted);
  }
  .dock-dl {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 1px;
    background: rgba(10, 9, 8, 0.78);
  }
  .dl-glyph {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 1px;
  }
  .dock-spinner {
    width: 15px;
    height: 15px;
    border: 2px solid rgba(255, 255, 255, 0.2);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: dock-spin 0.7s linear infinite;
  }
  .dock-pct {
    font-family: var(--font-pixel);
    font-size: 8px;
    color: var(--accent);
  }
  @keyframes dock-spin {
    to {
      transform: rotate(360deg);
    }
  }
  .dot {
    position: absolute;
    bottom: -6px;
    left: 50%;
    transform: translateX(-50%);
    width: 4px;
    height: 4px;
    background: var(--accent);
  }
  [data-pos="top"] .dot {
    bottom: auto;
    top: -6px;
  }
  [data-pos="left"] .dot {
    bottom: 50%;
    left: -6px;
    transform: translateY(50%);
  }
  [data-pos="right"] .dot {
    bottom: 50%;
    left: auto;
    right: -6px;
    transform: translateY(50%);
  }
  .tip {
    position: absolute;
    bottom: calc(100% + 9px);
    left: 50%;
    transform: translateX(-50%) scale(calc(1 / var(--s)));
    transform-origin: bottom center;
    padding: 3px 8px;
    background: var(--bg-app);
    border: 2px solid var(--border);
    color: var(--text);
    font-family: var(--font-pixel);
    font-size: 11px;
    white-space: nowrap;
    opacity: 0;
    pointer-events: none;
    transition: opacity 0.1s;
  }
  [data-pos="top"] .tip {
    bottom: auto;
    top: calc(100% + 9px);
    transform-origin: top center;
  }
  [data-pos="left"] .tip {
    bottom: auto;
    top: 50%;
    left: calc(100% + 9px);
    transform: translateY(-50%) scale(calc(1 / var(--s)));
    transform-origin: left center;
  }
  [data-pos="right"] .tip {
    bottom: auto;
    top: 50%;
    left: auto;
    right: calc(100% + 9px);
    transform: translateY(-50%) scale(calc(1 / var(--s)));
    transform-origin: right center;
  }
  .dock-item:hover .tip {
    opacity: 1;
  }
</style>
