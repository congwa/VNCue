/** 各种 Mac 的方块造型。都面朝 +z，底面在 y = 0。 */

export type Part = "base" | "head";
export type Tone = "body" | "bezel" | "key" | "pad" | "eye" | "vent" | "pixel";

export interface Cell {
  x: number;
  y: number;
  z: number;
  part: Part;
  tone: Tone;
  /** 屏幕像素的列和行，左下角为 0。 */
  col: number;
  row: number;
}

export interface Shape {
  cells: Cell[];
  /** 头部（或屏幕）的转轴。 */
  pivot: [number, number, number];
  /** 有屏幕的机器用像素显示表情，没有的在机身上长眼睛。 */
  screen: boolean;
  /** 线缆接入点，相对机器中心。 */
  port: [number, number, number];
  top: number;
}

/** 表情：给出哪些像素是黑的。屏幕为 9 列 7 行。 */
export const COLS = 9;
export const ROWS = 7;
const MOUTHS = [
  ["2,2", "3,1", "4,1", "5,1", "6,2"],
  ["3,1", "4,1", "5,1"],
  ["3,1", "3,2", "4,1", "4,2", "5,1", "5,2"],
  ["3,2", "4,1", "5,2"],
  ["2,1", "3,1", "4,1", "5,1", "6,1"],
];
export type Face = 0 | 1 | 2 | 3 | 4;

export function faceInk(face: Face, col: number, row: number, blink: boolean) {
  if (col === 2 || col === 6) {
    if (row === 5 && !blink) return true;
    if (row === 4) return true;
  }
  return MOUTHS[face]!.includes(`${col},${row}`);
}

const cell = (x: number, y: number, z: number, part: Part, tone: Tone, col = 0, row = 0): Cell => ({ x, y, z, part, tone, col, row });

/** 带边框的屏幕，11 × 9，底边在 y0。 */
function panel(y0: number, z: number): Cell[] {
  const cells: Cell[] = [];
  for (let i = 0; i < COLS + 2; i++)
    for (let j = 0; j < ROWS + 2; j++) {
      const inside = i > 0 && i <= COLS && j > 0 && j <= ROWS;
      cells.push(cell(i - 5, y0 + j, z, "head", inside ? "pixel" : "bezel", i - 1, j - 1));
    }
  return cells;
}

function laptop(): Shape {
  const cells = panel(1.5, -3.5);
  for (let x = -5; x <= 5; x++)
    for (let z = 0; z < 8; z++) {
      const key = z >= 1 && z <= 3 && Math.abs(x) <= 4;
      const pad = z >= 5 && z <= 6 && Math.abs(x) <= 1;
      cells.push(cell(x, 0.5, z - 3.5, "base", key ? "key" : pad ? "pad" : "body"));
    }
  return { cells, pivot: [0, 1.5, -3.5], screen: true, port: [5.6, 0.4, -1], top: 10 };
}

function desktop(): Shape {
  const cells = panel(4.5, 0);
  for (let x = -5; x <= 5; x++) cells.push(cell(x, 3.5, 0, "head", "body"));
  for (let x = -3; x <= 3; x++) for (let y = 5; y <= 11; y++) cells.push(cell(x, y + 0.5, -1, "head", "body"));
  for (let x = -1; x <= 1; x++) for (let y = 1; y <= 4; y++) cells.push(cell(x, y + 0.5, -2, "base", "body"));
  for (let x = -2; x <= 2; x++) for (let z = -3; z <= 1; z++) cells.push(cell(x, 0.5, z, "base", "body"));
  return { cells, pivot: [0, 6, -1.5], screen: true, port: [-2.6, 0.4, -1], top: 14 };
}

/** 没有屏幕的机器：空心盒子，正面有眼睛。 */
function box(w: number, h: number, d: number, eyeRow: number, vents: (col: number, row: number) => boolean): Shape {
  const cells: Cell[] = [];
  const eye = Math.floor(w / 2) - 1;
  for (let i = 0; i < w; i++)
    for (let j = 0; j < h; j++)
      for (let k = 0; k < d; k++) {
        if (i > 0 && i < w - 1 && j > 0 && j < h - 1 && k > 0 && k < d - 1) continue;
        const front = k === d - 1;
        const isEye = front && j === eyeRow && (i === eye - 1 || i === w - eye);
        const tone: Tone = isEye ? "eye" : front && vents(i, j) ? "vent" : "body";
        cells.push(cell(i - (w - 1) / 2, j + 0.5, k - (d - 1) / 2, "head", tone));
      }
  return { cells, pivot: [0, 0, 0], screen: false, port: [0, 0.4, d / 2], top: h };
}

export const SHAPES = {
  laptop: laptop(),
  desktop: desktop(),
  mini: box(8, 3, 7, 1, () => false),
  studio: box(8, 6, 7, 3, (i, j) => j === 1 && i > 0 && i < 7),
  tower: box(6, 10, 7, 7, (i, j) => j > 0 && j < 6 && (i + j) % 2 === 0 && i > 0 && i < 5),
} satisfies Record<string, Shape>;

export type Kind = keyof typeof SHAPES;
