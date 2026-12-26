import * as THREE from "three";
import { RoundedBoxGeometry } from "three/examples/jsm/geometries/RoundedBoxGeometry.js";

/** 写着设备名或地址的牌子。 */
export function makePlate(text: string, [w, h]: [number, number], fill: string, ink: string, font: string) {
  const c = document.createElement("canvas");
  c.height = 192;
  c.width = Math.round((192 * w) / h);
  const g = c.getContext("2d")!;
  g.fillStyle = fill;
  g.fillRect(0, 0, c.width, c.height);
  let px = 104;
  g.font = `800 ${px}px ${font}`;
  px *= Math.min(1, (c.width * 0.84) / g.measureText(text).width);
  g.font = `800 ${px}px ${font}`;
  g.fillStyle = ink;
  g.textAlign = "center";
  g.textBaseline = "middle";
  g.fillText(text, c.width / 2, c.height / 2 + px * 0.04);
  const map = new THREE.CanvasTexture(c);
  map.colorSpace = THREE.SRGBColorSpace;
  map.anisotropy = 8;

  const group = new THREE.Group();
  const box = new THREE.Mesh(new RoundedBoxGeometry(w + 0.4, h + 0.4, 0.8, 3, 0.18), new THREE.MeshStandardMaterial({ color: fill, roughness: 0.62 }));
  const face = new THREE.Mesh(new THREE.PlaneGeometry(w, h), new THREE.MeshStandardMaterial({ map, roughness: 0.62 }));
  face.position.z = 0.406;
  box.castShadow = box.receiveShadow = face.receiveShadow = true;
  group.add(box, face);
  return group;
}
