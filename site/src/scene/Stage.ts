import * as THREE from "three";
import type { Lang } from "../content";
import { Air, Cable, GREEN, type Wave } from "./Link";
import { Dot, Machine, type Pose, REST } from "./Machine";
import { makePlate } from "./Plate";
import type { Face, Kind } from "./shapes";
import { clamp01, type Keys, smooth, track } from "./track";
import { World } from "./World";

/**
 * 滚动进度 P 的整数部分对应一幕：
 * 0 首屏，1 按名称连接，2 插线，3 无线与外出，4 多台，5 图标，6 安装。
 */
const FRIENDS: { kind: Kind; at: [number, number]; turn: number; face: Face }[] = [
  { kind: "mini", at: [-15, -1], turn: 0.5, face: 1 },
  { kind: "studio", at: [-9, -12], turn: 0.3, face: 2 },
  { kind: "tower", at: [12, -11], turn: -0.35, face: 3 },
  { kind: "laptop", at: [17, 0], turn: -0.6, face: 4 },
];
/** 第四幕里主机所在的序号。 */
const HOME = 2;

const ADDRESSES = ["192.168.1.20", "10.0.0.7", "169.254.10.2"];
const NAME = { zh: "我的 Mac", en: "My Mac" };

/** 图标的四种状态依次出现。 */
const STATES: { wave: Wave | "wired"; seconds: number }[] = [
  { wave: "wired", seconds: 2.4 },
  { wave: "steady", seconds: 2 },
  { wave: "three", seconds: 2.4 },
  { wave: "broken", seconds: 2 },
];
const LOOP = STATES.reduce((n, s) => n + s.seconds, 0);

const HOST_X: Keys = [[0.55, 5.5], [0.95, 9], [1.12, 9], [1.3, 3], [1.46, 3], [1.8, 6.5], [2.62, 6.5], [3, 13], [3.55, 13], [3.95, 2], [4.62, 2], [5, 6], [5.6, 6], [5.99, 6], [6, 5.5]];
const HOST_Z: Keys = [[0.55, -5], [0.95, -9], [1.12, -9], [1.3, -20], [1.46, -20], [1.8, -5], [2.62, -5], [3, -34], [3.55, -34], [3.95, -14], [4.62, -14], [5, 0], [5.99, 0], [6, -5]];

const a = new THREE.Vector3();
const b = new THREE.Vector3();

export class Stage {
  private readonly world: World;
  private readonly mine = new Machine("laptop");
  private readonly host = new Machine("desktop");
  private readonly friends = FRIENDS.map((f) => new Machine(f.kind));
  private readonly cables = Array.from({ length: FRIENDS.length + 1 }, () => new Cable());
  private readonly air = new Air();
  private readonly dot = new Dot();
  private readonly name: THREE.Group;
  private readonly addresses: THREE.Group[];
  private readonly observer: ResizeObserver;
  private before = performance.now();
  private target = 0;
  private progress = 0;
  private pointer = { x: 0, y: 0 };
  private look = { x: 0, y: 0 };
  private frame = 0;
  private time = 0;
  private dirty = true;

  constructor(
    private readonly canvas: HTMLCanvasElement,
    private still: boolean,
    lang: Lang,
  ) {
    this.world = new World(canvas);
    this.name = makePlate(NAME[lang], [8.4, 2.1], "#0c0c0d", "#ffffff", '"Bricolage Grotesque Variable", "PingFang SC", sans-serif');
    this.addresses = ADDRESSES.map((text) => makePlate(text, [9.6, 1.6], "#c4c4c7", "#0c0c0d", '"JetBrains Mono Variable", monospace'));
    this.world.scene.add(
      this.mine.object,
      this.host.object,
      this.air.object,
      this.dot.object,
      this.name,
      ...this.addresses,
      ...this.friends.map((f) => f.object),
      ...this.cables.map((c) => c.object),
    );
    this.observer = new ResizeObserver(() => this.resize());
    this.observer.observe(canvas);
    this.resize();
    window.addEventListener("pointermove", this.onPointer, { passive: true });
    document.addEventListener("visibilitychange", this.onVisible);
    this.loop();
  }

  /** 设定滚动目标，画面会平滑追上。 */
  scrollTo(p: number, jump = false) {
    this.target = p;
    if (jump || this.still) this.progress = p;
    this.dirty = true;
  }

  /** 切换“减弱动态效果”：静止时只在滚动后重绘一次。 */
  setStill(still: boolean) {
    this.still = still;
    this.dirty = true;
  }

  isPortrait() {
    return this.world.width / this.world.height < 0.9;
  }

  dispose() {
    cancelAnimationFrame(this.frame);
    this.observer.disconnect();
    window.removeEventListener("pointermove", this.onPointer);
    document.removeEventListener("visibilitychange", this.onVisible);
    this.world.dispose();
  }

  private onPointer = (e: PointerEvent) => {
    this.pointer.x = (e.clientX / window.innerWidth) * 2 - 1;
    this.pointer.y = (e.clientY / window.innerHeight) * 2 - 1;
  };

  private onVisible = () => {
    cancelAnimationFrame(this.frame);
    if (!document.hidden) {
      this.before = performance.now();
      this.loop();
    }
  };

  private resize() {
    this.world.resize(this.canvas.clientWidth, this.canvas.clientHeight);
    this.dirty = true;
  }

  private loop = () => {
    this.frame = requestAnimationFrame(this.loop);
    const now = performance.now();
    const dt = Math.min((now - this.before) / 1000, 0.05);
    this.before = now;
    if (this.still) {
      if (!this.dirty) return;
    } else {
      this.time += dt;
      const ease = 1 - Math.exp(-dt * 7);
      this.progress += (this.target - this.progress) * ease;
      this.look.x += (this.pointer.x - this.look.x) * ease * 0.6;
      this.look.y += (this.pointer.y - this.look.y) * ease * 0.6;
    }
    this.dirty = false;
    this.update(this.progress, this.time);
    this.world.render();
  };

  private update(p: number, t: number) {
    const last = p >= 5.995;
    const icon = last ? 0 : track(p, [[4.66, 0], [5, 1]]);
    const herd = last ? 0 : track(p, [[3.6, 0], [3.95, 1], [4.55, 1], [4.75, 0]]);
    const blink = !this.still && t % 4.1 < 0.14;

    // 我的笔记本：始终在前面，图标一幕里缩成圆点。
    const mine: Pose = {
      ...REST,
      x: last ? -5 : track(p, [[0.6, -5], [1, -6], [3, -6], [3.95, 1], [4.6, 1], [5, -9]]),
      z: last ? 6 : track(p, [[0, 6], [3.5, 6], [3.95, 9], [4.6, 9], [5, 0]]),
      turn: last ? 0.42 : track(p, [[0, 0.42], [1, 0.34], [2, 0.42], [3, 0.3], [3.6, 0.3], [3.95, 0]]),
      nod: this.look.y * 0.04,
      size: 1 - smooth(icon * 1.8),
    };

    // 另一台 Mac。
    const x = track(p, HOST_X);
    const z = track(p, HOST_Z);
    const speed = p > 0.5 && p < 4 ? Math.hypot(track(p + 0.02, HOST_X) - x, track(p + 0.02, HOST_Z) - z) : 0;
    const stride = Math.abs(Math.sin(p * 34));
    const run = clamp01(speed * 1.2);
    const turn = last ? -0.36 : track(p, [[0, -0.36], [0.9, -0.42], [1.12, -0.42], [1.3, -0.1], [1.46, -0.1], [1.8, -0.36], [2.6, -0.36], [3, -0.22], [3.6, -0.22], [3.95, -0.05], [4.6, -0.05], [5, 0]]);
    const host: Pose = {
      ...REST,
      x,
      z,
      turn,
      y: stride * run * 2.2,
      squash: run * (1 - stride),
      look: this.look.x * 0.34 * (1 - icon),
      nod: this.look.y * 0.12 + Math.sin(t * 1.5) * 0.012,
      blink,
    };

    // 第四幕：每隔一会儿换一台。
    const turnTime = this.still ? 0 : t / 1.7;
    const chosen = herd > 0.5 && !this.still ? (Math.floor(turnTime) + HOME) % (FRIENDS.length + 1) : HOME;
    const since = turnTime % 1;
    const hop = herd > 0.5 && !this.still ? Math.sin(clamp01(since * 3.2) * Math.PI) : 0;

    const link = last ? 1 : track(p, [[0.55, 1], [0.78, 0], [1.98, 0], [2.28, 1], [2.64, 1], [2.84, 0]]);
    const air = last ? 0 : track(p, [[0.66, 0], [0.9, 1], [1.74, 1], [1.96, 0], [2.82, 0], [3.06, 1], [3.56, 1], [3.7, 0]]);
    const shown = last ? 1 : track(p, [[1.72, 1], [1.8, 0], [2.24, 0], [2.42, 1], [2.72, 1], [2.8, 0], [3.1, 0], [3.28, 1]]);
    const faces: Face[] = [FRIENDS[0]!.face, FRIENDS[1]!.face, 0, FRIENDS[2]!.face, FRIENDS[3]!.face];

    this.host.set({ ...host, y: host.y + (chosen === HOME ? hop * 1.6 * herd : 0) });
    this.mine.set({ ...mine, on: herd > 0.5 && !this.still ? clamp01(since * 3) : shown, face: faces[chosen]!, blink });

    this.friends.forEach((machine, i) => {
      const f = FRIENDS[i]!;
      const slot = i < HOME ? i : i + 1;
      const size = smooth(herd * 1.8 - i * 0.2);
      const pose: Pose = {
        ...REST,
        x: f.at[0],
        z: f.at[1],
        turn: f.turn,
        y: (1 - size) * 6 + (chosen === slot ? hop * 1.6 : 0),
        face: f.face,
        blink: !this.still && (t + i * 0.9) % 3.7 < 0.14,
        size: size * 0.92,
      };
      machine.set(pose);
      machine.at(machine.shape.port, pose, b);
      this.mine.at([(slot - HOME) * 2, 0.4, -4], mine, a);
      this.cables[slot]!.set(a, b, { reach: chosen === slot ? herd * clamp01(since * 3.4) : 0, time: t, slack: 0.35 });
    });

    // 主机的线。图标一幕里拉直成横线。
    const state = this.iconState(t);
    this.host.at([this.host.shape.port[0], 0.4, this.host.shape.port[2]], host, b);
    this.mine.at(herd > 0 ? [0, 0.4, -4] : this.mine.shape.port, mine, a);
    if (icon > 0.4) {
      const solid = state === "wired" ? smooth((icon - 0.4) / 0.5) : 0;
      a.set(-7.9, 9, 0);
      b.set(0.4, 9, 0);
      this.cables[HOME]!.set(a, b, { reach: solid, time: t, slack: 0, thick: 1.5, lead: GREEN });
      this.air.set(a, b, { size: solid ? 0 : 1, time: t, tone: 0x1b1b1c, lift: 0, wave: state === "wired" ? "steady" : state, dots: 3, dot: 1.5 });
    } else {
      const reach = herd > 0.02 ? (chosen === HOME ? herd * (this.still ? 1 : clamp01(since * 3.4)) : 0) : link;
      this.cables[HOME]!.set(a, b, { reach, time: t, slack: herd > 0 ? 0.35 : 1 });
      this.mine.at([4, 10.6, -5.8], mine, a);
      this.host.at([-6.4, 11, 0], host, b);
      this.air.set(a, b, { size: air, time: t, tone: 0x1b1b1c, lift: 7 + a.distanceTo(b) * 0.16 });
    }
    this.dot.tint(0x1b1b1c);
    this.dot.set(-11, 9, 0, smooth((icon - 0.45) / 0.5) * 1.05);

    this.plates(p, host);
    this.aim(last ? 6 : p);
  }

  private iconState(t: number): Wave | "wired" {
    if (this.still) return "wired";
    let left = t % LOOP;
    for (const s of STATES) {
      // 断开时闪两下。
      if (left < s.seconds) return s.wave === "broken" && left < 0.8 && Math.floor(left / 0.2) % 2 ? "steady" : s.wave;
      left -= s.seconds;
    }
    return "wired";
  }

  /** 名牌一直跟着机器，地址牌每次换网络就掉下来。 */
  private plates(p: number, host: Pose) {
    const keep = track(p, [[0.6, 0], [0.76, 1], [1.62, 1], [1.74, 0]]);
    this.name.visible = keep > 0.01;
    this.name.position.set(host.x, host.y + 18.9, host.z);
    this.name.rotation.y = host.turn * 0.5;
    this.name.scale.setScalar(Math.max(keep, 0.001));

    const spans: [number, number][] = [[0.68, 1.1], [1.27, 1.44], [1.54, 1.64]];
    this.addresses.forEach((plate, i) => {
      const [from, to] = spans[i]!;
      const enter = smooth((p - from) / 0.08);
      const fall = clamp01((p - to) / 0.14);
      plate.visible = enter > 0.01 && fall < 1;
      // 掉落的牌子留在原地，不跟着机器走。
      const at = fall > 0 ? { x: track(to, HOST_X), z: track(to, HOST_Z), y: 0 } : host;
      plate.position.set(at.x, at.y + 16 - fall * fall * 14, at.z + fall * 5);
      plate.rotation.set(fall * 2.2, host.turn * 0.5, fall * 0.5);
      plate.scale.setScalar(Math.max(enter * (1 - smooth((fall - 0.8) / 0.2)), 0.001));
    });
  }

  /** 镜头：宽屏把主体放在右侧给文字让位，竖屏放在下半部分。 */
  private aim(p: number) {
    const portrait = this.isPortrait();
    const aspect = this.world.width / this.world.height;
    const dist = track(p, [[0, 66], [1, 90], [1.6, 90], [2, 70], [2.6, 70], [3, 96], [3.5, 96], [4, 108], [4.6, 108], [5, 78], [5.6, 78], [6, 66]]);
    const far = dist * (portrait ? (0.8 / aspect) * track(p, [[0, 1.12], [1, 1], [2, 1.22], [3, 1], [4, 1.14], [5, 1], [6, 1.12]]) : Math.max(1.06, 1.76 / aspect));
    this.world.aim({
      dist: far,
      focus: [track(p, [[0, 0], [1, 1], [2, 0], [3, 3], [4, 2.5], [4.6, 2.5], [5, -1.5], [5.6, -1.5], [6, 0]]), track(p, [[0, 6], [1, 8], [2, 6.4], [3, 9], [4, 4], [5, 8], [6, 6]]), track(p, [[0, 0], [1, -3], [2, 0], [3, -10], [4, -3], [5, 0], [6, 0]])],
      lift: track(p, [[0, 0.3], [1, 0.26], [2, 0.36], [3, 0.2], [4, 0.5], [4.6, 0.5], [5, 0.06], [5.6, 0.06], [6, 0.3]]),
      orbit: track(p, [[0, 0], [1, 0.1], [2, -0.12], [3, 0.12], [4, 0], [5, 0.16], [6, 0]]),
      shift: portrait ? [0, track(p, [[0, 0.3], [1, 0.22]])] : [0.24, 0],
      span: track(p, [[0, 24], [1, 34], [2, 26], [3, 52], [4, 40], [5, 26], [6, 24]]),
    });
  }
}
