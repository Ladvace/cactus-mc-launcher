<script lang="ts">
  import { onMount, onDestroy } from "svelte";
  import { SkinViewer, IdleAnimation } from "skinview3d";
  import { settingsStore } from "#lib/stores/settings.svelte";

  interface Props {
    skin: string;
    model?: "classic" | "slim";
    cape?: string;
    width?: number;
    height?: number;
  }
  let { skin, model = "classic", cape = "", width = 200, height = 280 }: Props =
    $props();

  let canvas = $state<HTMLCanvasElement>();
  let viewer: SkinViewer | undefined;

  function applySkin() {
    if (!viewer || !skin) return;
    viewer
      .loadSkin(skin, { model: model === "slim" ? "slim" : "default" })
      .catch(() => {});
  }
  function applyCape() {
    if (!viewer) return;
    if (cape) viewer.loadCape(cape).catch(() => {});
    else viewer.resetCape();
  }

  onMount(() => {
    if (!canvas) return;
    viewer = new SkinViewer({ canvas, width, height });
    viewer.autoRotateSpeed = 0.5;
    applyMotion();
    viewer.controls.enableZoom = false;
    viewer.controls.enablePan = false;
    applySkin();
    applyCape();
  });

  onDestroy(() => viewer?.dispose());

  function applyMotion() {
    if (!viewer) return;
    const still = !!settingsStore.settings.reduceMotion;
    viewer.autoRotate = !still;
    viewer.animation = still ? null : new IdleAnimation();
  }
  $effect(() => {
    void settingsStore.settings.reduceMotion;
    applyMotion();
  });

  $effect(() => {
    void skin;
    void model;
    applySkin();
  });
  $effect(() => {
    void cape;
    applyCape();
  });
</script>

<canvas bind:this={canvas} class="skin-canvas"></canvas>

<style>
  .skin-canvas {
    display: block;
    cursor: grab;
  }
  .skin-canvas:active {
    cursor: grabbing;
  }
</style>
