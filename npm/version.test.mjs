import { newer } from "./version.mjs";

it("按语义化版本判断是否需要更新", () => {
  const order = ["0.1.9", "0.1.10", "0.2.0-1", "0.2.0-alpha", "0.2.0-alpha.1", "0.2.0-beta", "0.2.0-beta.2", "0.2.0-beta.10", "0.2.0", "0.2.1-beta.1", "1.0.0"];
  for (const [i, a] of order.entries()) for (const [j, b] of order.entries()) expect(newer(a, b), `${a} 与 ${b}`).toBe(i > j);
  expect(newer("0.2.0+build.2", "0.2.0+build.1")).toBe(false);
});
