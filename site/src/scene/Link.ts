import * as THREE from "three";
import { blockGeometry, blockMaterial } from "./Machine";
import { clamp01, smooth } from "./track";

export const GREEN = 0x16b657;
const PULSE = new THREE.Color(0xa9ffc8);
const N = 72;
const DOTS = 15;
const UP = new THREE.Vector3(0, 1, 0);

const m = new THREE.Matrix4();
const q = new THREE.Quaternion();
const s = new THREE.Vector3();
const p = new THREE.Vector3();
const tangent = new THREE.Vector3();
const side = new THREE.Vector3();
const color = new THREE.Color();
const hidden = new THREE.Matrix4().makeScale(0, 0, 0);

function mesh(count: number) {
  const o = new THREE.InstancedMesh(blockGeometry, blockMaterial, count);
  o.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
  o.castShadow = o.receiveShadow = true;
  o.frustumCulled = false;
  o.setColorAt(0, color.set(0xffffff));
  return o;
}

/** 一根落在地上的数据线，从 a 伸向 b，两端都有插头。 */
export class Cable {
  readonly object = mesh(N + 1);
  private readonly curve = new THREE.CubicBezierCurve3();

  /**
   * @param reach 0 收回，1 接到对面
   * @param slack 弯曲程度，0 为直线
   */
  set(a: THREE.Vector3, b: THREE.Vector3, o: { reach: number; time: number; slack?: number; tone?: number; thick?: number; lead?: number }) {
    const { object, curve } = this;
    object.visible = o.reach > 0.002;
    if (!object.visible) return;
    const slack = o.slack ?? 1;
    const length = a.distanceTo(b);
    side.subVectors(b, a).normalize().cross(UP).multiplyScalar(length * 0.34 * slack);
    curve.v0.copy(a);
    curve.v3.copy(b);
    curve.v1.lerpVectors(a, b, 0.33).add(side);
    curve.v2.lerpVectors(a, b, 0.67).sub(side);
    const span = curve.getLength() / N;
    const thick = o.thick ?? 0.62;
    const base = color.set(o.tone ?? GREEN).clone();
    for (let i = 0; i < N; i++) {
      const u = (i + 0.5) / N;
      if (u > o.reach) {
        object.setMatrixAt(i, hidden);
        continue;
      }
      curve.getPointAt(u, p);
      curve.getTangentAt(u, tangent);
      q.setFromUnitVectors(side.set(1, 0, 0), tangent);
      // 光点沿着线跑向笔记本。
      const wave = Math.max(0, Math.sin((u * 3 + o.time * 0.9) * Math.PI * 2) - 0.72) / 0.28;
      const swell = 1 + wave * 0.35;
      object.setMatrixAt(i, m.compose(p, q, s.set((span / 0.94) * 1.12, thick * swell, thick * swell)));
      object.setColorAt(i, color.copy(base).lerp(PULSE, wave * 0.75));
    }
    // 伸出去的那一头是插头。
    const tip = clamp01(o.reach);
    curve.getPointAt(tip, p);
    curve.getTangentAt(tip, tangent);
    q.setFromUnitVectors(side.set(1, 0, 0), tangent);
    object.setMatrixAt(N, m.compose(p, q, s.set(1.5, thick * 1.6, thick * 2)));
    object.setColorAt(N, color.set(o.lead ?? 0xf2f2f3));
    object.instanceMatrix.needsUpdate = true;
    object.instanceColor!.needsUpdate = true;
  }
}

export type Wave = "flow" | "steady" | "three" | "broken";

/** 无线：一串悬空的方块。`lift` 为 0 时是直线，用于图标。 */
export class Air {
  readonly object = mesh(DOTS);
  private readonly curve = new THREE.QuadraticBezierCurve3();

  set(a: THREE.Vector3, b: THREE.Vector3, o: { size: number; time: number; tone: number; lift?: number; wave?: Wave; dots?: number; dot?: number }) {
    const { object, curve } = this;
    object.visible = o.size > 0.002;
    if (!object.visible) return;
    const wave = o.wave ?? "flow";
    const dots = o.dots ?? DOTS;
    curve.v0.copy(a);
    curve.v2.copy(b);
    curve.v1.lerpVectors(a, b, 0.5).y += o.lift ?? 8;
    const base = color.set(o.tone).clone();
    for (let i = 0; i < DOTS; i++) {
      if (i >= dots) {
        object.setMatrixAt(i, hidden);
        continue;
      }
      const u = (i + 0.5) / dots;
      curve.getPointAt(u, p);
      let k = 1;
      if (wave === "flow") k = 0.8 + 0.35 * Math.max(0, Math.sin((u * 2 + o.time * 0.7) * Math.PI * 2));
      if (wave === "three") k = Math.floor(o.time * 3) % (dots + 1) > i ? 1 : 0.45;
      if (wave === "broken") k = Math.abs(u - 0.5) < 0.2 ? 0 : 1;
      const grow = smooth(o.size * 1.8 - u * 0.8);
      object.setMatrixAt(i, m.compose(p, q.identity(), s.setScalar((o.dot ?? 0.78) * k * grow)));
      object.setColorAt(i, color.copy(base));
    }
    object.instanceMatrix.needsUpdate = true;
    object.instanceColor!.needsUpdate = true;
  }
}
