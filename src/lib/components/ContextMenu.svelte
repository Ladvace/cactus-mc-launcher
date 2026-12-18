<script lang="ts" module>
  export interface MenuItem {
    label?: string;
    icon?: string;
    danger?: boolean;
    disabled?: boolean;
    separator?: boolean;
    onSelect?: () => void;
  }
</script>

<script lang="ts">
  import Icon from "./Icon.svelte";

  interface Props {
    x: number;
    y: number;
    items: MenuItem[];
    onClose: () => void;
  }
  let { x, y, items, onClose }: Props = $props();

  let menuEl = $state<HTMLDivElement>();
  let pos = $state<{ x: number; y: number } | null>(null);

  // Measure while hidden, then nudge the menu so it stays inside the viewport.
  $effect(() => {
    const el = menuEl;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    let nextX = x;
    let nextY = y;
    if (x + rect.width > window.innerWidth - 8) nextX = window.innerWidth - rect.width - 8;
    if (y + rect.height > window.innerHeight - 8)
      nextY = window.innerHeight - rect.height - 8;
    pos = { x: Math.max(8, nextX), y: Math.max(8, nextY) };
  });

  function select(item: MenuItem) {
    if (item.disabled || item.separator) return;
    item.onSelect?.();
    onClose();
  }

  function onWindowPointerDown(event: PointerEvent) {
    if (menuEl && !menuEl.contains(event.target as Node)) onClose();
  }
</script>

<svelte:window
  onpointerdown={onWindowPointerDown}
  onkeydown={(event) => event.key === "Escape" && onClose()}
  onwheel={onClose}
  onresize={onClose}
/>

<div data-puzzle="container"
  bind:this={menuEl}
  class="menu"
  style="left:{pos?.x ?? x}px; top:{pos?.y ?? y}px; visibility:{pos
    ? 'visible'
    : 'hidden'};"
  role="menu"
  tabindex="-1"
>
  {#each items as item}
    {#if item.separator}
      <div class="sep"></div>
    {:else}
      <button
        class="item"
        class:danger={item.danger}
        disabled={item.disabled}
        role="menuitem"
        onclick={() => select(item)}
      >
        {#if item.icon}<Icon name={item.icon} size={14} />{/if}
        <span>{item.label}</span>
      </button>
    {/if}
  {/each}
</div>

<style>
  .menu {
    position: fixed;
    z-index: 200;
    min-width: 176px;
    padding: 5px;
    background: var(--bg-raised);
    border: 2px solid var(--border);
    border-radius: 0;
    box-shadow: var(--shadow-md),
      inset 2px 2px 0 rgba(255, 255, 255, 0.05),
      inset -2px -2px 0 rgba(0, 0, 0, 0.3);
    animation: pop 0.1s ease;
  }
  .item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 8px 10px;
    background: transparent;
    border: none;
    border-radius: 0;
    color: var(--text-secondary);
    font-size: 13px;
    font-weight: 500;
    text-align: left;
  }
  .item :global(.hn) {
    color: var(--text-muted);
  }
  .item:hover:not(:disabled) {
    background: var(--bg-hover);
    color: var(--text);
  }
  .item:hover:not(:disabled) :global(.hn) {
    color: var(--accent);
  }
  .item:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }
  .item.danger {
    color: var(--danger);
  }
  .item.danger:hover:not(:disabled) {
    background: color-mix(in srgb, var(--danger) 12%, transparent);
    color: var(--danger);
  }
  .item.danger:hover:not(:disabled) :global(.hn) {
    color: var(--danger);
  }
  .sep {
    height: 2px;
    margin: 5px 4px;
    background: var(--border-subtle);
  }
  @keyframes pop {
    from {
      opacity: 0;
      transform: translateY(-4px) scale(0.98);
    }
  }
</style>
