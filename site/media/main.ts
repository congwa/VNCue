/** 生成图标、README 动图和分享预览图的画面。由 scripts/render-media.mjs 驱动，不进入网站。 */
import "@fontsource-variable/bricolage-grotesque";
import "@fontsource-variable/jetbrains-mono";
import "../src/generated/heading-font.css";
import * as THREE from "three";
import type { Lang } from "../src/content";
import { Air, Cable, GREEN } from "../src/scene/Link";
import { Machine, type Pose, REST } from "../src/scene/Machine";
import { clamp01, type Keys, smooth, track } from "../src/scene/track";
import { World } from "../src/scene/World";

const query = new URLSearchParams(location.search);
const mode = query.get("mode") ?? "demo";
const lang = (query.get("lang") ?? "zh") as Lang;
document.body.className = mode;

const TEXT = {
  zh: {
    captions: ["按设备名连接，不用查 IP", "插数据线，自动走直连", "在菜单栏打开屏幕共享", "远程控制另一台 Mac"],
    name: "我的 Mac mini",
    route: "USB 直连 · <1 ms",
    items: [["打开屏幕共享", "⌃⌘V"], ["SSH 终端", ""], ["共享文件夹", ""], ["线路", "›"], ["更多", "›"]],
    wired: "USB 直连",
  },
  en: {
    captions: ["Connect by name, not by IP", "Uses a direct cable when plugged in", "Open Screen Sharing from the menu bar", "Control another Mac"],
    name: "My Mac mini",
    route: "USB Direct · <1 ms",
    items: [["Open Screen Sharing", "⌃⌘V"], ["SSH Terminal", ""], ["Shared Folders", ""], ["Route", "›"], ["More", "›"]],
    wired: "USB Direct",
  },
}[lang];

const el = (tag: string, className: string, parent: HTMLElement = document.body) => {
  const e = parent.appendChild(document.createElement(tag));
  e.className = className;
  return e;
};
const a = new THREE.Vector3();
const b = new THREE.Vector3();

function pair(world: World) {
  const mine = new Machine("laptop");
  const host = new Machine("desktop");
  const cable = new Cable();
  const air = new Air();
  world.scene.add(mine.object, host.object, cable.object, air.object);
  return { mine, host, cable, air };
}

function icon() {
  const tile = el("div", "tile");
  const canvas = el("canvas", "", tile) as HTMLCanvasElement;
  const world = new World(canvas, 1);
  world.resize(tile.clientWidth, tile.clientHeight);
  const host = new Machine("desktop");
  const line = new Air();
  world.scene.add(host.object, line.object);
  host.set({ ...REST, x: 2 });
  // 与菜单栏图标对应：左边进来的线，右边的显示器。
  line.set(a.set(-14.2, 9, 0), b.set(-3.7, 9, 0), { size: 1, time: 0, tone: GREEN, lift: 0, wave: "steady", dots: 5, dot: 2.15 });
  world.aim({ focus: [0.2, 7.2, 0], dist: 40, lift: 0.14, orbit: -0.32, span: 26 });
  world.render();
}

function og() {
  const canvas = el("canvas", "") as HTMLCanvasElement;
  const world = new World(canvas, 1);
  world.resize(1280, 640);
  const { mine, host, cable, air } = pair(world);
  const minePose: Pose = { ...REST, x: -5, z: 6, turn: 0.42 };
  const hostPose: Pose = { ...REST, x: 5.5, z: -5, turn: -0.36 };
  mine.set(minePose);
  host.set(hostPose);
  air.object.visible = false;
  cable.set(mine.at(mine.shape.port, minePose, a), host.at(host.shape.port, hostPose, b), { reach: 1, time: 0.3 });
  world.aim({ focus: [0, 6, 0], dist: 66, lift: 0.3, orbit: 0, shift: [0.255, 0], span: 24 });
  world.render();
  el("div", "card").innerHTML = "<b>VNCue</b><h1>Control<br>another Mac</h1><p>macOS menu bar app. Free for noncommercial use.</p>";
}

/** 菜单栏图标，与应用里的一致：点线为无线，依次亮起为识别中，实线为有线。 */
const glyph = (line: string) =>
  `<svg width="46" height="24" viewBox="0 0 46 24" fill="none" stroke="#fff" stroke-width="2.6" stroke-linecap="round"><circle cx="5" cy="11" r="3.6" fill="#fff" stroke="none"/>${line}<rect x="25" y="4" width="17" height="13" rx="3"/><path d="M30 21.500h7"/></svg>`;
const three = (lit: number) => [13, 17, 21].map((x, i) => `<circle cx="${x}" cy="11" r="1.5" fill="#fff" stroke="none" opacity="${lit > i ? 1 : 0.35}"/>`).join("");

function demo() {
  const canvas = el("canvas", "") as HTMLCanvasElement;
  const world = new World(canvas, 1);
  world.resize(1200, 675);
  const { mine, host, cable, air } = pair(world);
  const bar = el("div", "bar");
  bar.innerHTML = '<b>VNCue</b><div class="icon"></div><span>9:41</span>';
  const status = bar.querySelector<HTMLElement>(".icon")!;
  const menu = el("div", "menu");
  menu.innerHTML =
    `<div class="head">${TEXT.name}<small>${TEXT.route.replace("<", "&lt;")}</small></div>` +
    TEXT.items.map(([label, key], i) => `${i === 3 ? "<hr>" : ""}<div class="item">${label}<span>${key}</span></div>`).join("");
  const first = menu.querySelector(".item")!;
  const caption = el("div", "caption");
  const speed = el("div", "speed");
  const cursor = el("div", "cursor");
  cursor.innerHTML = '<svg width="34" height="40" viewBox="0 0 17 20"><path d="M2 1.500v14l3.600-3.300 2.300 5.300 2.700-1.200-2.300-5.200h4.900z" fill="#0c0c0d" stroke="#fff" stroke-width="1.300" stroke-linejoin="round"/></svg>';

  const X: Keys = [[4.3, 760], [5.1, 1058], [5.7, 1058], [6.3, 868], [7.1, 868], [7.9, 700]];
  const Y: Keys = [[4.3, 560], [5.1, 20], [5.7, 20], [6.3, 152], [7.1, 152], [7.9, 620]];

  const draw = (t: number) => {
    const step = t < 2 ? 0 : t < 4.3 ? 1 : t < 6.9 ? 2 : 3;
    caption.textContent = TEXT.captions[step]!;
    const wired = t >= 3.3;
    status.innerHTML = glyph(wired ? '<path d="M12.500 11h9"/>' : t >= 2.3 ? three((Math.floor((t - 2.3) * 5) % 3) + 1) : three(3));
    speed.innerHTML = wired ? `<i style="background:#16b657"></i>${TEXT.wired} &lt;1 ms` : '<i style="background:#8d8d90"></i>Wi‑Fi 46 ms';

    const open = track(t, [[5.2, 0], [5.36, 1], [6.86, 1], [6.98, 0]]);
    status.classList.toggle("open", open > 0);
    menu.style.opacity = String(open);
    menu.style.visibility = open > 0 ? "" : "hidden";
    first.classList.toggle("hot", t > 6.15 && !(t > 6.6 && t < 6.7));
    cursor.style.left = `${track(t, X)}px`;
    cursor.style.top = `${track(t, Y)}px`;
    cursor.style.opacity = String(track(t, [[4.2, 0], [4.35, 1], [7.4, 1], [7.7, 0]]));

    const blink = (t > 1.1 && t < 1.25) || (t > 8.9 && t < 9.05) || (t > 9.2 && t < 9.35);
    // 接上时另一台跳一下，画面出现时两台一起跳。
    const hop = Math.sin(clamp01((t - 3.3) / 0.45) * Math.PI) * 1.4;
    const both = Math.sin(clamp01((t - 8.05) / 0.45) * Math.PI) * 1.4;
    const minePose: Pose = { ...REST, x: -10, z: 5, turn: 0.4, y: both, on: clamp01((t - 7.1) / 0.8), blink };
    const hostPose: Pose = { ...REST, x: 4, z: -5, turn: -0.3, y: hop + both, blink };
    mine.set(minePose);
    host.set(hostPose);
    const reach = track(t, [[2.3, 0], [3.3, 1]]);
    cable.set(mine.at(mine.shape.port, { ...minePose, y: 0 }, a), host.at(host.shape.port, { ...hostPose, y: 0 }, b), { reach, time: t });
    mine.at([4, 10.6, -5.8], minePose, a);
    host.at([-6.4, 11, 0], hostPose, b);
    air.set(a, b, { size: 1 - smooth((t - 2) / 0.4), time: t / 0.7 / 2, tone: 0xb9b9bb, lift: 7, dots: 9 });
    // 画面出现时镜头推近。
    const near = track(t, [[6.9, 0], [7.9, 1]]);
    world.aim({ focus: [-3 * near, 5.2, 0], dist: 72 - near * 13, lift: 0.3, orbit: 0, shift: [-0.09 * (1 - near), 0.015 - near * 0.05], span: 28 });
    world.render();
  };
  Object.assign(window, { draw, DURATION: 9.6 });
  draw(Number(query.get("t") ?? 0));
}

await Promise.all(['800 50px "Bricolage Grotesque Variable"', '700 30px "JetBrains Mono Variable"'].map((f) => document.fonts.load(f)));
({ icon, og, demo })[mode as "icon" | "og" | "demo"]();
await document.fonts.ready;
document.body.dataset.ready = "true";
