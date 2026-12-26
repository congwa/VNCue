import * as THREE from "three";
import { RoomEnvironment } from "three/examples/jsm/environments/RoomEnvironment.js";

/** 渲染器、灯光和地面。官网、动图和图标共用。 */
export class World {
  readonly renderer: THREE.WebGLRenderer;
  readonly scene = new THREE.Scene();
  readonly camera = new THREE.PerspectiveCamera(26, 1, 1, 500);
  readonly key = new THREE.DirectionalLight(0xffffff, 2.5);
  readonly ground: THREE.Mesh;
  width = 1;
  height = 1;

  constructor(canvas: HTMLCanvasElement, ratio = Math.min(window.devicePixelRatio, 2)) {
    this.renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: true, powerPreference: "high-performance" });
    this.renderer.setPixelRatio(ratio);
    this.renderer.shadowMap.enabled = true;
    this.renderer.shadowMap.type = THREE.PCFShadowMap;
    this.renderer.toneMapping = THREE.NeutralToneMapping;

    const pmrem = new THREE.PMREMGenerator(this.renderer);
    this.scene.environment = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
    this.scene.environmentIntensity = 0.55;
    pmrem.dispose();

    this.key.castShadow = true;
    this.key.shadow.mapSize.set(2048, 2048);
    this.key.shadow.radius = 5;
    this.key.shadow.bias = -0.0006;
    this.key.shadow.normalBias = 0.04;
    this.scene.add(this.key, this.key.target);

    this.ground = new THREE.Mesh(new THREE.PlaneGeometry(500, 500), new THREE.ShadowMaterial({ opacity: 0.26 }));
    this.ground.rotation.x = -Math.PI / 2;
    this.ground.receiveShadow = true;
    this.scene.add(this.ground);
  }

  resize(width: number, height: number) {
    this.width = Math.max(1, width);
    this.height = Math.max(1, height);
    this.renderer.setSize(this.width, this.height, false);
  }

  /** 镜头围绕焦点：lift 为俯角，orbit 为水平角，shift 把主体移到画面一侧。 */
  aim(o: { focus: [number, number, number]; dist: number; lift: number; orbit: number; shift?: [number, number]; span: number }) {
    const { camera, key } = this;
    const [x, y, z] = o.focus;
    camera.position.set(x + Math.sin(o.orbit) * Math.cos(o.lift) * o.dist, y + Math.sin(o.lift) * o.dist, z + Math.cos(o.orbit) * Math.cos(o.lift) * o.dist);
    camera.lookAt(x, y, z);
    camera.aspect = this.width / this.height;
    const [dx, dy] = o.shift ?? [0, 0];
    camera.setViewOffset(this.width, this.height, -dx * this.width, -dy * this.height, this.width, this.height);
    key.target.position.set(x, 0, z);
    key.position.set(x - 18, 48, z + 28);
    const cam = key.shadow.camera;
    cam.left = cam.bottom = -o.span;
    cam.right = cam.top = o.span;
    cam.near = 1;
    cam.far = 170;
    cam.updateProjectionMatrix();
  }

  render() {
    this.renderer.render(this.scene, this.camera);
  }

  dispose() {
    this.renderer.dispose();
  }
}
