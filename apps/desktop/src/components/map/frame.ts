// The map's per-frame writer, in named steps: the bulb (core), its forming
// skin, the empty map's invite, the generation tag, every clove with its
// label, stem and root, and the pulled copy. Each reads the scene's springs
// and sets attributes on the elements SceneView handed it.

import { BULB_R, type BulbShape, contourRadius } from "./bulb";
import { CORE_RADIUS, edgeGeom, quadPath, stemPath } from "./layout";
import {
  FAIL_MS,
  FLY_MS,
  LABEL_IN_MS,
  type NodeState,
  RECOIL_MS,
  type Scene,
  SHIFT_MS,
  SWAP_MS,
  SWEEP_MS,
} from "./scene";

/** Element handles for one clove, filled by ref callbacks. */
export type Parts = {
  g?: SVGGElement | null;
  rot?: SVGGElement | null;
  huddle?: SVGGElement | null;
  skins?: SVGGElement | null;
  label?: SVGGElement | null;
  edge?: SVGPathElement | null;
  leader?: SVGGElement | null;
  badge?: SVGGElement | null;
  root?: SVGGElement | null;
};

/** What the writer needs to know of a scene node's data. */
export type FrameNode = {
  angle: number;
  ring: number;
  parent: string | null;
  leaderRel: readonly [number, number, number, number] | null;
};

type Ref<T> = { current: T };

/** Everything SceneView draws that moves, outside the cloves. */
export type FrameRefs = {
  core: Ref<SVGGElement | null>;
  breath: Ref<SVGGElement | null>;
  column: Ref<SVGGElement | null>;
  forming: Ref<SVGPathElement | null>;
  formingLength: Ref<number>;
  dots: Ref<SVGTSpanElement | null>;
  invite: Ref<SVGGElement | null>;
  nudge: Ref<SVGGElement | null>;
  cloveTag: Ref<SVGGElement | null>;
  cloveFocus: Ref<{ id: string; age: number } | null>;
  shape: Ref<BulbShape>;
  ghost: Ref<SVGGElement | null>;
  ghostStem: Ref<SVGPathElement | null>;
  parts: Ref<Map<string, Parts>>;
};

export const reducedMotion = () =>
  typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;

/** The empty map's invite: where the ghost clove peeks out (up and to the right), and its nudge's period. */
export const INVITE_ANGLE = -Math.PI / 4;
export const INVITE_UX = Math.cos(INVITE_ANGLE);
export const INVITE_UY = Math.sin(INVITE_ANGLE);
/** The ghost's rest place, out from the bulb's centre. */
export const INVITE_REST = BULB_R + 10;
const INVITE_MS = 3000;

const deg = (rad: number) => (rad * 180) / Math.PI;
const clamp01 = (v: number) => Math.max(0, Math.min(1, v));

/** Where the bulb is this frame, and how far each older rim is through a new generation's shift. */
type Core = { cx: number; cy: number; shiftOf: (age: number) => number };

/** The writer SceneView registers on the scene's clock. */
export function frameWriter<D extends FrameNode>(scene: Scene<D>, r: FrameRefs) {
  return (now: number) => {
    const core = writeCore(scene, r, now);
    writeForming(scene, r, now);
    writeInvite(scene, r, now, core);
    writeCloveTag(scene, r, core);
    for (const n of scene.nodes.values()) {
      const p = r.parts.current.get(n.id);
      if (p) writeClove(scene, n, p, now, core, r.shape.current);
    }
    writeGhost(scene, r, core);
  };
}

function writeCore<D>(scene: Scene<D>, r: FrameRefs, now: number): Core {
  const cx = scene.core.x.v;
  const cy = scene.core.y.v;
  r.core.current?.setAttribute("transform", `translate(${cx} ${cy})`);
  // Refreshing: the outer skin swells and settles, slowly.
  const breath = scene.breathing ? Math.sin((now / 1700) * Math.PI * 2) : 0;
  const breathScale = scene.breathing ? 1.01 + 0.01 * breath : 1;
  // A new generation settling: the new rim shrinks from where it formed onto the bulb...
  const sk = Math.min(1, (now - scene.shiftAt) / SHIFT_MS);
  const se = 1 - (1 - sk) ** 3;
  const shifting = sk < 1;
  r.breath.current?.setAttribute("transform", `scale(${shifting ? 1.08 + (1 - 1.08) * se : breathScale})`);
  r.breath.current?.style.setProperty("--breath", `${(breath + 1) / 2}`);
  r.column.current?.setAttribute("transform", `translate(${cx} ${cy}) scale(${breathScale})`);
  // ...and each older rim moves in from where the one before it was.
  const shiftOf = (age: number) => {
    if (!shifting || age <= 0) return 1;
    const from = (1 - 0.2 * (age - 1)) / (1 - 0.2 * age);
    return from + (1 - from) * se;
  };
  for (const el of r.column.current?.children ?? []) {
    const age = Number((el as SVGElement).dataset?.age ?? 0);
    if (age > 0) el.setAttribute("transform", `scale(${shiftOf(age)})`);
  }
  return { cx, cy, shiftOf };
}

/** The skin forming round the bulb: drawn round and round while the refresh runs, faded out if it fails. */
function writeForming<D>(scene: Scene<D>, r: FrameRefs, now: number) {
  const fm = r.forming.current;
  if (!fm) return;
  r.formingLength.current ||= fm.getTotalLength?.() ?? 0;
  const L = r.formingLength.current;
  const failing = now - scene.failAt < FAIL_MS;
  if (scene.breathing && !reducedMotion()) {
    const t = (now % SWEEP_MS) / SWEEP_MS;
    fm.style.strokeDasharray = `${L} ${L}`;
    fm.style.strokeDashoffset = `${L * (1 - t)}`;
    fm.style.setProperty("--appear", "1");
  } else if (failing) {
    fm.style.strokeDashoffset = "0";
    fm.style.setProperty("--appear", `${1 - (now - scene.failAt) / FAIL_MS}`);
  } else fm.style.setProperty("--appear", "0");
}

/** Pinned to the bulb; only its ghost and stem nudge out every few seconds (further when the bulb is hovered). */
function writeInvite<D>(scene: Scene<D>, r: FrameRefs, now: number, { cx, cy }: Core) {
  if (r.invite.current && scene.inviting) {
    r.invite.current.setAttribute("transform", `translate(${Math.round(cx)} ${Math.round(cy)})`);
    const beat = reducedMotion() ? 0.5 : (1 - Math.cos(((now % INVITE_MS) / INVITE_MS) * Math.PI * 2)) / 2;
    const out = (scene.bulbHover ? 22 : 8) * beat;
    r.nudge.current?.setAttribute("transform", `translate(${INVITE_UX * out} ${INVITE_UY * out})`);
  }
  if (r.dots.current) r.dots.current.textContent = ".".repeat(1 + (Math.floor(now / 400) % 3));
}

/** The hovered (else picked) clove's generation tag, just inside its root's dot so the dot stays visible. */
function writeCloveTag<D>(scene: Scene<D>, r: FrameRefs, { cx, cy }: Core) {
  const cf = r.cloveFocus.current;
  const at = cf ? scene.at(cf.id) : undefined;
  if (!r.cloveTag.current || !cf || !at) return;
  const dir = Math.atan2(at.y - cy, at.x - cx);
  const rad = contourRadius(r.shape.current, cf.age, dir) - 11;
  r.cloveTag.current.setAttribute("transform", `translate(${cx + Math.cos(dir) * rad} ${cy + Math.sin(dir) * rad})`);
}

/** Where a clove is drawn this frame: pulled, swaying in flight, and which way it points. */
type Placed = { x: number; y: number; o: number; dx: number; dy: number; len: number; dir: number };

function writeClove<D extends FrameNode>(
  scene: Scene<D>,
  n: NodeState<D>,
  p: Parts,
  now: number,
  core: Core,
  shape: BulbShape,
) {
  const at = placeClove(scene, n, now, core);
  const { x, y, o, dir } = at;
  const spin = n.leaving === "fly" ? (1 - o) * 480 * n.turn : 0;
  const peel = scene.peeling.has(n.id) ? (now % 900) / 900 : null;
  const wobble = peel === null ? 0 : -24 * Math.sin(Math.PI * Math.min(1, peel / 0.8));
  p.g?.setAttribute("transform", `translate(${x} ${y}) scale(${Math.max(0.01, n.s.v)})`);
  p.g?.style.setProperty("--appear", `${o}`);
  p.rot?.setAttribute("transform", `rotate(${deg(dir) + 90 + spin + wobble})`);
  p.huddle?.setAttribute("transform", `rotate(${deg(dir)})`);
  if (p.skins) writeSkins(p.skins, peel);
  if (p.label) writeLabel(p.label, n, at, now);
  if (p.leader) writeLeader(p.leader, n, at);
  if (p.badge) {
    p.badge.setAttribute("transform", `translate(${x - Math.sin(dir) * 24} ${y + Math.cos(dir) * 24})`);
    p.badge.style.setProperty("--appear", `${o}`);
  }
  if (p.edge) writeEdge(scene, p.edge, n, at, now, core);
  if (p.root) writeRoot(p.root, n, at, core, shape);
}

function placeClove<D extends FrameNode>(scene: Scene<D>, n: NodeState<D>, now: number, { cx, cy }: Core): Placed {
  const off = scene.pullOffset(n.id);
  // A flying clove sways across its path like a leaf.
  const flyT = n.fly ? Math.min(1, (now - n.fly.at) / FLY_MS) : 0;
  const sway = n.fly ? Math.sin(flyT * Math.PI * 3) * 26 * (1 - flyT * 0.4) * n.turn : 0;
  const x = n.x.v + off.dx + (n.fly ? -n.fly.uy * sway : 0);
  const y = n.y.v + off.dy + (n.fly ? n.fly.ux * sway : 0);
  const dx = x - cx;
  const dy = y - cy;
  const len = Math.hypot(dx, dy);
  // Which way the clove points: away from the image, from where it is now.
  const dir = len > 4 ? Math.atan2(dy, dx) : n.data.angle;
  return { x, y, o: clamp01(n.o.v), dx, dy, len, dir };
}

/**
 * Rewinding peels the skins: outermost first, each lifts, slides off along
 * the clove's tip (local -y, the rotation turns it outward) and fades.
 */
function writeSkins(skins: SVGGElement, peel: number | null) {
  const layers = [...skins.children] as SVGGElement[];
  layers.forEach((c, i) => {
    const sx = Number(c.dataset.sx);
    const sy = Number(c.dataset.sy);
    const order = layers.length - 1 - i;
    const t = peel === null ? 0 : clamp01((peel - order * 0.12) / 0.6);
    const lift = 1 + 0.12 * t;
    c.setAttribute("transform", `translate(0 ${-16 * t}) scale(${sx * lift} ${sy * lift})`);
    c.setAttribute("opacity", `${1 - t}`);
  });
}

function writeLabel<D>(label: SVGGElement, n: NodeState<D>, { x, y, o }: Placed, now: number) {
  // A label moving far fades out where it was, then in where it goes.
  const sw = n.swap ? Math.min(1, (now - n.swap.at) / SWAP_MS) : 1;
  const lrx = sw < 0.5 && n.swap ? n.swap.x : n.rx.v;
  const lry = sw < 0.5 && n.swap ? n.swap.y : n.ry.v;
  label.setAttribute("transform", `translate(${x + lrx + n.lx.v} ${y + lry + n.ly.v})`);
  // Handed over from a drop: the name fades in once the clove has nearly arrived.
  const labelIn = n.labelAt === null ? 1 : clamp01((now - n.labelAt - 400) / LABEL_IN_MS);
  label.style.setProperty("--appear", `${o * Math.abs(1 - 2 * sw) * labelIn}`);
}

function writeLeader<D extends FrameNode>(leader: SVGGElement, n: NodeState<D>, { x, y, o }: Placed) {
  const lr = n.data.leaderRel;
  if (!lr) return;
  const [line, dot] = leader.children;
  line.setAttribute("x1", `${x + lr[0]}`);
  line.setAttribute("y1", `${y + lr[1]}`);
  line.setAttribute("x2", `${x + lr[2]}`);
  line.setAttribute("y2", `${y + lr[3]}`);
  dot.setAttribute("cx", `${x + lr[2]}`);
  dot.setAttribute("cy", `${y + lr[3]}`);
  leader.style.setProperty("--appear", `${n.lx.v || n.ly.v ? 0 : o}`);
}

/** Its stem: to its parent clove or the bulb; a flying leaf has let go, and its snapped stem recoils. */
function writeEdge<D extends FrameNode>(
  scene: Scene<D>,
  edge: SVGPathElement,
  n: NodeState<D>,
  { x, y, o }: Placed,
  now: number,
  { cx, cy }: Core,
) {
  let d = "";
  let recoil = false;
  if (n.fly) {
    // Snapped: the stem springs back to its root, with a little wobble.
    const r = (now - n.fly.at) / RECOIL_MS;
    if (r < 1) {
      recoil = true;
      const k = (1 - (1 - r) ** 3) * (1 + 0.15 * Math.sin(r * Math.PI * 3) * (1 - r));
      const ex = n.fly.x + (n.fly.rootX - n.fly.x) * Math.min(1.05, k);
      const ey = n.fly.y + (n.fly.rootY - n.fly.y) * Math.min(1.05, k);
      if (Math.hypot(ex - n.fly.rootX, ey - n.fly.rootY) > 2) d = stemPath(n.fly.rootX, n.fly.rootY, ex, ey);
    }
  } else {
    const from = n.data.parent ? scene.at(n.data.parent) : undefined;
    if (from) d = stemPath(from.x, from.y, x, y);
    else {
      const e = edgeGeom(cx, cy, x, y, n.data.ring);
      if (e) d = quadPath(e);
    }
  }
  edge.setAttribute("d", d);
  edge.style.setProperty("--appear", `${recoil ? 1 : o}`);
  edge.classList.toggle("map-edge-recoil", recoil);
}

/** A top-level clove's root: from its generation's contour inside the bulb out to the bulb's rim. */
function writeRoot<D extends FrameNode>(
  root: SVGGElement,
  n: NodeState<D>,
  { o, dx, dy, len, dir }: Placed,
  { cx, cy, shiftOf }: Core,
  shape: BulbShape,
) {
  const [path, tip] = root.children;
  const ux = len ? dx / len : 0;
  const uy = len ? dy / len : 0;
  const r = contourRadius(shape, n.data.ring, dir) * shiftOf(n.data.ring);
  path.setAttribute("d", `M ${cx + ux * r} ${cy + uy * r} L ${cx + ux * CORE_RADIUS} ${cy + uy * CORE_RADIUS}`);
  tip.setAttribute("cx", `${cx + ux * r}`);
  tip.setAttribute("cy", `${cy + uy * r}`);
  root.style.setProperty("--appear", `${n.leaving === "fly" ? 0 : o}`);
}

/** The pulled copy (a fork's) or sprout (the image's), with its stem. */
function writeGhost<D>(scene: Scene<D>, r: FrameRefs, { cx, cy }: Core) {
  const g = scene.ghost;
  const gp = g.pull;
  const el = r.ghost.current;
  if (!el || !gp) return;
  const live = scene.pull === gp;
  let at = live ? scene.ghostAt(gp) : { x: g.x.v, y: g.y.v };
  const home = scene.ghostHome(gp);
  let stem = "";
  if (gp.target.kind === "image") {
    // It sits at least on the image's rim, seen coming out of it, on an image edge's sweep.
    const ddx = at.x - cx;
    const ddy = at.y - cy;
    const l = Math.hypot(ddx, ddy) || 1;
    const out = Math.max(l, CORE_RADIUS - 8);
    at = { x: cx + (ddx / l) * out, y: cy + (ddy / l) * out };
    const e = edgeGeom(cx, cy, at.x, at.y, 0);
    if (e && out > CORE_RADIUS + 4) stem = quadPath(e);
  } else if (Math.hypot(at.x - home.x, at.y - home.y) > 20) {
    stem = stemPath(home.x, home.y, at.x, at.y);
  }
  const base = gp.target.kind === "image" ? 0.35 + 0.65 * gp.strain : 0.55 + 0.45 * gp.strain;
  const scale = live ? base : base * Math.max(0.2, g.s.v);
  const dir = Math.atan2(at.y - cy, at.x - cx);
  el.setAttribute("transform", `translate(${at.x} ${at.y})`);
  el.style.setProperty("--appear", `${clamp01(g.o.v)}`);
  const [body] = el.children;
  body?.setAttribute("transform", `scale(${scale}) rotate(${deg(dir) + 90})`);
  r.ghostStem.current?.setAttribute("d", stem);
  r.ghostStem.current?.style.setProperty("--appear", `${clamp01(g.o.v)}`);
}
