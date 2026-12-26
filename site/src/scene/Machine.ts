import * as THREE from "three";
import { RoundedBoxGeometry } from "three/examples/jsm/geometries/RoundedBoxGeometry.js";
import { COLS, type Face, faceInk, type Kind, type Part, SHAPES, type Shape, type Tone } from "./shapes";
import { mix, smooth } from "./track";

export interface Pose {
  x: number;
  y: number;
  z: number;
  /** 朝向，弧度。 */
  turn: number;
  /** 屏幕左右转动和俯仰。 */
  look: number;
  nod: number;
  /** 笔记本开合：0 合上，1 打开。 */
  lid: number;
  /** 屏幕：0 关，1 显示表情，中间为逐列点亮。 */
  on: number;
  face: Face;
  blink: boolean;
  /** 落地时压扁。 */
  squash: number;
  /** 0 不可见。 */
  size: number;
}

export const REST: Pose = { x: 0, y: 0, z: 0, turn: 0, look: 0, nod: 0, lid: 1, on: 1, face: 0, blink: false, squash: 0, size: 1 };

const TONES: Record<Tone, number> = {
  body: 0xf2f2f3,
  bezel: 0x1b1b1c,
  key: 0x2c2c2e,
  pad: 0xb4b4b6,
  eye: 0x0c0c0d,
  vent: 0x8d8d90,
  pixel: 0x3b3b3e,
};
const OFF = new THREE.Color(TONES.pixel);
const LIT = new THREE.Color(0xffffff).multiplyScalar(1.25);
const INK = new THREE.Color(0x0c0c0d);
const BODY = new THREE.Color(TONES.body);

export const blockGeometry = new RoundedBoxGeometry(0.94, 0.94, 0.94, 3, 0.13);
export const blockMaterial = new THREE.MeshStandardMaterial({ roughness: 0.62, metalness: 0 });

const parts: Record<Part, THREE.Matrix4> = { base: new THREE.Matrix4(), head: new THREE.Matrix4() };
const m = new THREE.Matrix4();
const q = new THREE.Quaternion();
const e = new THREE.Euler();
const v = new THREE.Vector3();
const s = new THREE.Vector3();
const forward = new THREE.Vector3();
const color = new THREE.Color();

export class Machine {
  readonly object: THREE.InstancedMesh;
  readonly shape: Shape;

  constructor(private readonly kind: Kind) {
    this.shape = SHAPES[kind];
    const { cells } = this.shape;
    this.object = new THREE.InstancedMesh(blockGeometry, blockMaterial, cells.length);
    this.object.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
    this.object.castShadow = true;
    this.object.receiveShadow = true;
    this.object.frustumCulled = false;
    cells.forEach((c, i) => this.object.setColorAt(i, color.set(TONES[c.tone])));
  }

  /** 机器上某一点在场景里的位置。 */
  at(local: [number, number, number], pose: Pose, out = new THREE.Vector3()) {
    out.set(...local).multiplyScalar(pose.size);
    out.applyAxisAngle(THREE.Object3D.DEFAULT_UP, pose.turn);
    return out.add(v.set(pose.x, pose.y, pose.z));
  }

  set(p: Pose) {
    const { object, shape } = this;
    object.visible = p.size > 0.001;
    if (!object.visible) return;
    object.position.set(p.x, p.y, p.z);
    object.rotation.y = p.turn;
    object.scale.set(p.size * (1 + p.squash * 0.08), p.size * (1 - p.squash * 0.14), p.size * (1 + p.squash * 0.08));

    const [px, py, pz] = shape.pivot;
    const fold = this.kind === "laptop" ? mix(Math.PI / 2, -0.3, p.lid) : 0;
    const yaw = this.kind === "laptop" ? 0 : p.look;
    parts.head.makeRotationFromEuler(e.set(fold + p.nod, yaw, 0, "YXZ")).multiply(m.makeTranslation(-px, -py, -pz));
    parts.head.premultiply(m.makeTranslation(px, py, pz));
    forward.set(0, 0, 1).transformDirection(parts.head);

    shape.cells.forEach((c, i) => {
      v.set(c.x, c.y, c.z).applyMatrix4(parts[c.part]);
      q.setFromRotationMatrix(parts[c.part]);
      s.setScalar(1);
      if (c.tone === "pixel") {
        // 从左到右逐列点亮，亮起时轻轻弹出。
        const t = smooth(p.on * 1.9 - (c.col / COLS) * 0.8 - c.row * 0.015);
        v.addScaledVector(forward, Math.sin(t * Math.PI) * 0.9);
        color.copy(OFF).lerp(faceInk(p.face, c.col, c.row, p.blink) ? INK : LIT, t);
        object.setColorAt(i, color);
      } else if (c.tone === "eye") {
        s.y = p.blink ? 0.22 : 1;
        object.setColorAt(i, p.blink ? color.copy(BODY).lerp(INK, 0.8) : INK);
      }
      object.setMatrixAt(i, m.compose(v, q, s));
    });
    object.instanceMatrix.needsUpdate = true;
    if (object.instanceColor) object.instanceColor.needsUpdate = true;
  }
}

/** 菜单栏图标左边的圆点。 */
export class Dot {
  readonly object = new THREE.InstancedMesh(blockGeometry, blockMaterial, 81);

  constructor() {
    let i = 0;
    for (let x = -2; x <= 2; x++)
      for (let y = -2; y <= 2; y++)
        for (let z = -1; z <= 1; z++) {
          if (Math.hypot(x, y, z * 1.4) > 2.35 || i >= 81) continue;
          this.object.setMatrixAt(i++, m.makeTranslation(x, y, z));
        }
    this.object.count = i;
    this.object.castShadow = this.object.receiveShadow = true;
    this.object.frustumCulled = false;
    this.tint(TONES.body);
  }

  tint(tone: number) {
    for (let i = 0; i < this.object.count; i++) this.object.setColorAt(i, color.set(tone));
    if (this.object.instanceColor) this.object.instanceColor.needsUpdate = true;
  }

  set(x: number, y: number, z: number, size: number) {
    this.object.visible = size > 0.001;
    this.object.position.set(x, y, z);
    this.object.scale.setScalar(Math.max(size, 0.001));
  }
}
