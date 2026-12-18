// Pixel-art jigsaw outlines for `.btn` and `[data-puzzle]` elements; installed by the root layout.
const U = 4;
export const PUZZLE_GAP = 2 * U;
const MAX_GAP = 3 * U;
const clearance = (gap: number) => Math.max(gap, 2);
const CORNER = U;
const SELECTOR = ".btn, [data-puzzle], input.input, textarea.input, select.select";

type Side = "top" | "right" | "bottom" | "left";
type Point = [number, number];

interface Block {
  from: number;
  to: number;
  height: number;
}

interface Joint {
  at: number;
  kind: 1 | -1;
  blocks: Block[];
  gap: number;
}

interface Nub {
  at: number;
  length: number;
}

function hash(text: string): number {
  let h = 2166136261;
  for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 16777619);
  return h >>> 0;
}

function random(seed: string): () => number {
  let a = hash(seed);
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function makeTab(seed: string, room: number, gap: number): { blocks: Block[]; centre: number; outOfFirst: boolean } | null {
  const rand = random(seed);
  const between = (low: number, high: number) => low + Math.floor(rand() * (Math.max(low, high) - low + 1));
  const available = Math.floor((room - 2 * clearance(gap)) / U);
  if (available < 2) return null;
  const size = available >= 14 ? "big" : available >= 6 ? "medium" : "small";
  const total = gap + (size === "big" ? between(2, 3) : size === "medium" ? 2 : 1) * U;
  const blocks: Block[] = [];
  let width: number;
  if (size === "small") {
    width = 2;
    blocks.push({ from: (-width * U) / 2, to: (width * U) / 2, height: total });
  } else {
    width = size === "big" ? between(7, Math.min(11, available)) : between(4, Math.min(6, available));
    const baseFrom = -Math.floor(width / 2) + (size === "big" ? between(-1, 1) : 0);
    const tipHeight = size === "big" ? between(2, 3) * U : U;
    const tipWidth = size === "big" ? between(3, Math.min(6, width - 3)) : between(2, width - 2);
    const tipFrom = baseFrom + between(1, width - tipWidth - 1);
    const base: Block = { from: baseFrom * U, to: (baseFrom + width) * U, height: Math.max(U, total - tipHeight) };
    blocks.push(base, { from: tipFrom * U, to: (tipFrom + tipWidth) * U, height: tipHeight });
    if (size === "big" && tipWidth >= 4 && base.height >= 2 * U && rand() < 0.35) {
      const capWidth = between(2, tipWidth - 2);
      const capFrom = tipFrom + between(1, tipWidth - capWidth - 1);
      base.height -= U;
      blocks.push({ from: capFrom * U, to: (capFrom + capWidth) * U, height: U });
    }
  }
  const slack = Math.max(0, available - width);
  return { blocks, centre: (rand() * 2 - 1) * (slack / 2) * U * 0.7, outOfFirst: rand() < 0.5 };
}

function jointOutline(joint: Joint): Point[] {
  const hole = joint.kind < 0;
  const grow = hole ? clearance(joint.gap) : 0;
  const layers: { from: number; to: number; bottom: number; top: number }[] = [];
  let depth = 0;
  joint.blocks.forEach((block, index) => {
    let bottom = depth;
    let top = depth + block.height;
    depth = top;
    if (hole) {
      bottom += index === 0 ? 0 : grow;
      top += grow;
      bottom = Math.max(0, bottom - joint.gap);
      top -= joint.gap;
      if (top <= 0) return;
    }
    layers.push({ from: block.from - grow, to: block.to + grow, bottom, top });
  });
  const left: Point[] = layers.flatMap((l) => [[l.from, l.bottom], [l.from, l.top]] as Point[]);
  const right: Point[] = [...layers].reverse().flatMap((l) => [[l.to, l.top], [l.to, l.bottom]] as Point[]);
  return [...left, ...right].map(([t, d]) => [t + joint.at, d * joint.kind]);
}

const jointSpan = (joint: Joint): [number, number] => [
  joint.at + Math.min(...joint.blocks.map((block) => block.from)) - clearance(joint.gap),
  joint.at + Math.max(...joint.blocks.map((block) => block.to)) + clearance(joint.gap),
];

function nubsFor(seed: string, length: number, joints: Joint[], hovered: boolean, button: boolean): Nub[] {
  if (length < (hovered ? 12 : 36) * U || (button && !hovered)) return [];
  const rand = random(hovered ? `${seed}:hover` : seed);
  const count = hovered ? [1, 1, 2][Math.floor(rand() * 3)] : [0, 1, 1, 2][Math.floor(rand() * 4)];
  const nubs: Nub[] = [];
  for (let i = 0; i < count * 4 && nubs.length < count; i++) {
    const nubLength = [1, 2, 2, 3][Math.floor(rand() * 4)] * U;
    const at = Math.round((CORNER + 4 * U + rand() * (length - nubLength - 2 * CORNER - 8 * U)) / U) * U;
    const clear =
      joints.every((j) => at + nubLength < jointSpan(j)[0] - U || at > jointSpan(j)[1] + U) &&
      nubs.every((n) => at + nubLength + 2 * U < n.at || at > n.at + n.length + 2 * U);
    if (clear) nubs.push({ at, length: nubLength });
  }
  return nubs;
}

function sideOutline(length: number, joints: Joint[], nubs: Nub[]): Point[] {
  const features: { at: number; points: Point[] }[] = [
    ...joints.map((joint) => ({ at: joint.at, points: jointOutline(joint) })),
    ...nubs.map((nub) => ({
      at: nub.at,
      points: [[nub.at, 0], [nub.at, U], [nub.at + nub.length, U], [nub.at + nub.length, 0]] as Point[],
    })),
  ].sort((a, b) => a.at - b.at);
  return [[CORNER, -CORNER], [CORNER, 0], ...features.flatMap((f) => f.points), [length - CORNER, 0]];
}

interface Piece {
  el: HTMLElement;
  x: number;
  y: number;
  w: number;
  h: number;
  key: string;
  pad: Record<Side, number>;
  joints: Record<Side, Joint[]>;
}

function keyOf(el: HTMLElement) {
  return el.dataset.puzzleKey || (el.textContent ?? "").trim().slice(0, 40) || el.className;
}

function mirror(blocks: Block[]): Block[] {
  return blocks.map((block) => ({ ...block, from: -block.to, to: -block.from }));
}

const holeDepth = (blocks: Block[], gap: number) =>
  blocks.reduce((sum, block) => sum + block.height, 0) + clearance(gap) - gap;

function fitTab(seed: string, room: number, gap: number, roomInFirst: number, roomInSecond: number) {
  const tab = makeTab(seed, room, gap);
  if (!tab) return null;
  const candidates = [
    tab,
    { ...tab, outOfFirst: !tab.outOfFirst },
    { ...tab, blocks: [{ from: -U, to: U, height: gap + U }] },
    { ...tab, blocks: [{ from: -U, to: U, height: gap + U }], outOfFirst: !tab.outOfFirst },
  ];
  return candidates.find((c) => holeDepth(c.blocks, gap) <= (c.outOfFirst ? roomInSecond : roomInFirst)) ?? null;
}

const isControl = (el: HTMLElement) =>
  el.dataset.puzzle !== "card" &&
  (el.classList.contains("btn") || el.dataset.puzzle === "field" || /^(BUTTON|INPUT|TEXTAREA|SELECT)$/.test(el.tagName));

function joinNeighbours(pieces: Piece[]) {
  for (const a of pieces) {
    for (const b of pieces) {
      // Controls (buttons, tabs, fields) stay plain; only cards, tiles and panels interlock.
      if (a === b || isControl(a.el) || isControl(b.el)) continue;
      const gapX = b.x - (a.x + a.w);
      if (gapX >= 0 && gapX <= MAX_GAP) {
        const from = Math.max(a.y, b.y) + CORNER;
        const to = Math.min(a.y + a.h, b.y + b.h) - CORNER;
        const tab = fitTab(`${a.key}>${b.key}`, to - from, gapX, a.pad.right, b.pad.left);
        if (tab) {
          const y = Math.round((from + to) / 2 + tab.centre);
          const kind = tab.outOfFirst ? 1 : -1;
          a.joints.right.push({ at: y - a.y, kind, blocks: tab.blocks, gap: gapX });
          b.joints.left.push({ at: b.y + b.h - y, kind: -kind as 1 | -1, blocks: mirror(tab.blocks), gap: gapX });
        }
      }
      const gapY = b.y - (a.y + a.h);
      if (gapY >= 0 && gapY <= MAX_GAP) {
        const from = Math.max(a.x, b.x) + CORNER;
        const to = Math.min(a.x + a.w, b.x + b.w) - CORNER;
        const tab = fitTab(`${a.key}v${b.key}`, to - from, gapY, a.pad.bottom, b.pad.top);
        if (tab) {
          const x = Math.round((from + to) / 2 + tab.centre);
          const kind = tab.outOfFirst ? 1 : -1;
          a.joints.bottom.push({ at: a.x + a.w - x, kind, blocks: mirror(tab.blocks), gap: gapY });
          b.joints.top.push({ at: x - b.x, kind: -kind as 1 | -1, blocks: tab.blocks, gap: gapY });
        }
      }
    }
  }
}

function outlineOf(piece: Piece): string {
  const { w, h } = piece;
  const sides: [Side, number, (p: Point) => Point][] = [
    ["top", w, ([t, d]) => [t, -d]],
    ["right", h, ([t, d]) => [w + d, t]],
    ["bottom", w, ([t, d]) => [w - t, h + d]],
    ["left", h, ([t, d]) => [-d, h - t]],
  ];
  const points: Point[] = [];
  for (const [side, length, place] of sides) {
    const joints = piece.joints[side].filter((joint) => {
      const [start, end] = jointSpan(joint);
      return start >= CORNER && end <= length - CORNER;
    });
    const hover = hovered.has(piece.el) && piece.el.dataset.puzzle !== "container";
    const control = isControl(piece.el);
    const nubs = nubsFor(`${piece.key}:${side}`, length, joints, hover, control);
    points.push(...sideOutline(length, joints, nubs).map(place));
  }
  return "M" + points.map(([x, y]) => `${Math.round(x)},${Math.round(y)}`).join("L") + "Z";
}

const hovered = new WeakSet<HTMLElement>();

const SVG_NS = "http://www.w3.org/2000/svg";
let clipIds = 0;

const isVoid = (el: HTMLElement) => /^(INPUT|TEXTAREA|SELECT|IMG)$/.test(el.tagName);
const siblings = new WeakMap<HTMLElement, SVGSVGElement>();

function shapeOf(el: HTMLElement): SVGSVGElement {
  let svg = isVoid(el) ? siblings.get(el) : el.querySelector<SVGSVGElement>(":scope > svg.puzzle-shape");
  if (!svg) {
    svg = document.createElementNS(SVG_NS, "svg") as SVGSVGElement;
    svg.setAttribute("class", isVoid(el) ? "puzzle-shape puzzle-shape-over" : "puzzle-shape");
    svg.setAttribute("aria-hidden", "true");
    if (isVoid(el)) {
      el.after(svg);
      siblings.set(el, svg);
    } else {
      el.prepend(svg);
    }
  }
  if (!svg.querySelector(".pz-fill")) {
    const id = `pz${++clipIds}`;
    svg.innerHTML =
      `<defs><clipPath id="${id}"><path class="pz-clip"/></clipPath></defs>` +
      `<path class="pz-edge"/><path class="pz-fill"/>` +
      `<g clip-path="url(#${id})"><path class="pz-light"/><path class="pz-dark"/></g>`;
  }
  return svg;
}

function usesOwnVariables(el: HTMLElement) {
  if (el.classList.contains("btn")) return true;
  // Custom properties inherit, so only a value that differs from the parent's is the piece's own.
  const own = getComputedStyle(el).getPropertyValue("--pz-fill").trim();
  const inherited = el.parentElement ? getComputedStyle(el.parentElement).getPropertyValue("--pz-fill").trim() : "";
  return own !== "" && own !== inherited;
}

function readColours(el: HTMLElement, svg: SVGSVGElement) {
  if (usesOwnVariables(el)) return;
  const transition = el.style.transition;
  el.style.transition = "none";
  el.classList.remove("pz-auto");
  const style = getComputedStyle(el);
  const fill = style.backgroundColor;
  const edgeWidth = parseFloat(style.borderTopWidth) || 0;
  const edge = edgeWidth > 0 ? style.borderTopColor : "transparent";
  const bevel = /inset/.test(style.boxShadow);
  el.classList.add("pz-auto");
  void el.offsetWidth;
  el.style.transition = transition;
  svg.style.setProperty("--pz-fill", fill);
  svg.style.setProperty("--pz-edge", edge);
  svg.style.setProperty("--pz-edge-w", `${edgeWidth || 1}px`);
  svg.style.setProperty("--pz-bevel", bevel ? "2px" : "0px");
  svg.style.setProperty("--pz-light", "rgba(255, 255, 255, 0.04)");
  svg.style.setProperty("--pz-dark", "rgba(0, 0, 0, 0.28)");
}

function paint(piece: Piece) {
  const d = outlineOf(piece);
  const svg = shapeOf(piece.el);
  if (isVoid(piece.el)) {
    Object.assign(svg.style, {
      left: `${piece.el.offsetLeft}px`,
      top: `${piece.el.offsetTop}px`,
      width: `${piece.w}px`,
      height: `${piece.h}px`,
    });
  } else {
    // Absolute children sit inside the border; the outline covers the border box.
    const style = getComputedStyle(piece.el);
    Object.assign(svg.style, {
      left: `-${style.borderLeftWidth}`,
      top: `-${style.borderTopWidth}`,
      width: `${piece.w}px`,
      height: `${piece.h}px`,
    });
  }
  const fill = svg.querySelector(".pz-fill")!;
  if (fill.getAttribute("d") === d) return;
  for (const path of svg.querySelectorAll("path")) path.setAttribute("d", d);
  if (piece.el.hasAttribute("data-puzzle-clip")) piece.el.style.clipPath = `path("${d}")`;
}

function paddingOf(el: HTMLElement): Record<Side, number> {
  const style = getComputedStyle(el);
  const declared = parseFloat(style.getPropertyValue("--pz-room")) || 0;
  const side = (name: string) =>
    Math.max(
      declared,
      (parseFloat(style.getPropertyValue(`padding-${name}`)) || 0) +
        (parseFloat(style.getPropertyValue(`border-${name}-width`)) || 0)
    );
  return { top: side("top"), right: side("right"), bottom: side("bottom"), left: side("left") };
}

function drawGroup(parent: Element) {
  const pieces: Piece[] = [];
  for (const child of parent.children) {
    if (!(child instanceof HTMLElement) || !child.matches(SELECTOR) || child.getClientRects().length === 0) continue;
    pieces.push({
      el: child,
      // offset* ignores transforms, so a press or animation doesn't reshape the group.
      x: child.offsetLeft,
      y: child.offsetTop,
      w: child.offsetWidth,
      h: child.offsetHeight,
      key: keyOf(child),
      pad: paddingOf(child),
      joints: { top: [], right: [], bottom: [], left: [] },
    });
  }
  if (pieces.length > 1) joinNeighbours(pieces);
  for (const piece of pieces) paint(piece);
}

const OWN_CLASSES = new Set(["puzzle-piece", "pz-auto"]);
const stateClasses = (className: string) =>
  className.split(/\s+/).filter((name) => name && !OWN_CLASSES.has(name)).sort().join(" ");
const ownClassesOnly = (before: string, after: string) => stateClasses(before) === stateClasses(after);

export function installPuzzles(root: HTMLElement = document.body) {
  const dirty = new Set<Element>();
  const recolour = new Set<HTMLElement>();
  const pieces = new Set<HTMLElement>();
  let frame = 0;

  const flush = () => {
    frame = 0;
    for (const el of recolour) if (el.isConnected) readColours(el, shapeOf(el));
    recolour.clear();
    for (const parent of dirty) if (parent.isConnected) drawGroup(parent);
    dirty.clear();
  };
  const schedule = () => {
    if (!frame) frame = requestAnimationFrame(flush);
  };
  const mark = (parent: Element | null) => {
    if (!parent) return;
    dirty.add(parent);
    schedule();
  };
  const refresh = (el: HTMLElement) => {
    recolour.add(el);
    mark(el.parentElement);
  };

  const sizes = new ResizeObserver((entries) => {
    for (const entry of entries) {
      const target = entry.target as HTMLElement;
      mark(target.matches(SELECTOR) ? target.parentElement : target);
    }
  });
  const adopt = (el: HTMLElement) => {
    if (pieces.has(el)) return;
    pieces.add(el);
    el.classList.add("puzzle-piece");
    shapeOf(el);
    el.addEventListener("pointerenter", () => (hovered.add(el), refresh(el)));
    el.addEventListener("pointerleave", () => (hovered.delete(el), refresh(el)));
    el.addEventListener("focusin", () => refresh(el));
    el.addEventListener("focusout", () => refresh(el));
    sizes.observe(el);
    if (el.parentElement) sizes.observe(el.parentElement);
    refresh(el);
  };
  const drop = (el: HTMLElement) => {
    pieces.delete(el);
    siblings.get(el)?.remove();
    siblings.delete(el);
  };
  const scan = (node: Node) => {
    if (!(node instanceof HTMLElement)) return;
    if (node.matches(SELECTOR)) adopt(node);
    node.querySelectorAll<HTMLElement>(SELECTOR).forEach(adopt);
  };

  const mutations = new MutationObserver((records) => {
    for (const record of records) {
      if (record.type === "attributes") {
        // Ignore changes to our own classes, or reading colours would retrigger itself.
        const el = record.target as HTMLElement;
        if (!el.matches(SELECTOR)) continue;
        if (!pieces.has(el)) adopt(el);
        else if (!(record.attributeName === "class" && ownClassesOnly(record.oldValue ?? "", el.className))) refresh(el);
        continue;
      }
      let piecesMoved = false;
      record.addedNodes.forEach((node) => {
        if (node instanceof HTMLElement && !node.classList.contains("puzzle-shape")) {
          scan(node);
          piecesMoved ||= node.matches(SELECTOR);
        }
      });
      record.removedNodes.forEach((node) => {
        if (!(node instanceof HTMLElement)) return;
        if (node.classList.contains("puzzle-piece")) (drop(node), (piecesMoved = true));
        node.querySelectorAll<HTMLElement>(".puzzle-piece").forEach(drop);
      });
      if (piecesMoved) mark(record.target as Element);
    }
  });
  mutations.observe(root, {
    childList: true,
    subtree: true,
    attributes: true,
    attributeOldValue: true,
    attributeFilter: ["data-puzzle", "data-puzzle-key", "class"],
  });
  const theme = new MutationObserver(() => pieces.forEach(refresh));
  theme.observe(document.documentElement, { attributes: true, attributeFilter: ["data-accent", "data-high-contrast", "style", "class"] });
  scan(root);

  return () => {
    cancelAnimationFrame(frame);
    sizes.disconnect();
    mutations.disconnect();
    theme.disconnect();
  };
}

export function puzzleGrid(grid: HTMLElement) {
  grid.classList.add("puzzle-grid");
  grid.style.gap = `${PUZZLE_GAP}px`;
}
