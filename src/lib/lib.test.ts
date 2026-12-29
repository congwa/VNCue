import { base, demoBridge, device } from "@/dev/demo";
import { setBridge } from "./bridge";
import type { Command, CommandError, Point, Push } from "./contract";
import { errorText, failureText, reasonText, texts } from "./i18n";
import { getSnapshot, receiver, resetLive } from "./live";
import { addDevice, saveDevice } from "./save";
import { runs, silences, ticks, toSeries } from "./series";
import { fromEvent, toCaps } from "./shortcut";
import { resolve, useUi } from "./ui";

const snap = (window: number, seq: number, version: number): Push => ({ window, seq, body: { type: "snapshot", snapshot: base({ version }) } });

describe("订阅", () => {
  it("丢弃旧窗口和重复的消息", () => {
    const receive = receiver(() => {}, () => {});
    receive(snap(2, 1, 10));
    receive(snap(1, 9, 99));
    receive(snap(2, 1, 50));
    expect(getSnapshot()?.version).toBe(10);
  });

  it("序号不连续时重新取完整快照", () => {
    const resync = vi.fn();
    const receive = receiver(() => {}, resync);
    receive(snap(1, 1, 1));
    receive(snap(1, 2, 2));
    expect(resync).not.toHaveBeenCalled();
    receive(snap(1, 5, 3));
    expect(resync).toHaveBeenCalledOnce();
  });

  it("旧版本的快照不会覆盖新版本", () => {
    const receive = receiver(() => {}, () => {});
    receive(snap(1, 1, 8));
    receive(snap(1, 2, 7));
    expect(getSnapshot()?.version).toBe(8);
  });
});

describe("页面定位", () => {
  const a = device("a", "A", "usb", 1, { isDefault: true });
  const b = device("b", "B", "wifi", 40);
  it("首页随设备数量变化，已移除的设备回到列表", () => {
    expect(resolve("home", null, base()).page).toBe("find");
    expect(resolve("home", null, base({ devices: [a] }))).toEqual({ page: "device", device: a });
    expect(resolve("home", null, base({ devices: [a, b] })).page).toBe("all");
    expect(resolve("device", "gone", base({ devices: [a, b] })).page).toBe("all");
    expect(resolve("all", null, base({ devices: [a] })).page).toBe("device");
    expect(resolve("device", "b", base({ devices: [a, b] })).device).toBe(b);
  });
});

describe("自动保存", () => {
  const d = device("a", "A", "usb", 1);
  it("别处同时改过时，以最新的为底再存，只覆盖自己改的那一项", async () => {
    const sent: Extract<Command, { type: "saveDevice" }>[] = [];
    const current = { ...d.config, rev: 7, name: "别处", sshUser: "sam" };
    setBridge({
      ...demoBridge("wired"),
      run: async (c) => {
        if (c.type !== "saveDevice") return;
        sent.push(c);
        if (c.baseRev !== 7) throw { type: "conflict", current } satisfies CommandError;
      },
    });
    expect(await saveDevice(d.config, { name: "我的" })).toBeNull();
    expect(sent.map((c) => c.baseRev)).toEqual([d.config.rev, 7]);
    expect(sent[1]!.draft).toMatchObject({ name: "我的", sshUser: "sam", makeDefault: false });
  });
  it("一直有冲突时不会没完没了", async () => {
    const run = vi.fn(async () => Promise.reject({ type: "conflict", current: d.config } satisfies CommandError));
    setBridge({ ...demoBridge("wired"), run });
    expect((await saveDevice(d.config, { name: "我的" }))?.type).toBe("conflict");
    expect(run).toHaveBeenCalledTimes(4);
  });
  it("添加后转到新设备的页面，快照先到后到都一样", async () => {
    for (const early of [true, false]) {
      let seq = 0;
      const receive = receiver(() => {}, () => {});
      const show = (devices: (typeof d)[]) => receive({ window: 1, seq: ++seq, body: { type: "snapshot", snapshot: base({ devices, version: seq }) } });
      show([d]);
      const added = device("b", "B", "wifi", 40);
      useUi.getState().go("find");
      setBridge({ ...demoBridge("wired"), run: async () => void (early && show([d, added])) });
      expect(await addDevice({ type: "addDevice", host: "b.local" })).toBeNull();
      if (!early) show([d, added]);
      expect(useUi.getState()).toMatchObject({ page: "device", device: "b" });
      resetLive();
    }
  });
});

describe("延迟曲线", () => {
  const p = (at: number, ms: number | null, segment = 1): Point => ({ at, link: "wifi", segment, ms });
  it("换了网络就分段，同一秒取最快的地址", () => {
    const s = toSeries([p(1000, 40), p(1100, 30), p(2000, 41), p(3000, 9, 2)]);
    expect(s.map((x) => x.samples.map((y) => y.ms))).toEqual([[30, 41], [9]]);
  });
  it("无回应和缺样本都留空，不连成直线", () => {
    const samples = [1, 2, 3, 4, 20].map((s) => ({ at: s * 1000, ms: s === 3 ? null : 5 }));
    expect(runs(samples).map((r) => r.length)).toEqual([2, 1, 1]);
    expect(silences(samples)).toEqual([{ from: 3000, to: 4000 }]);
  });
  it("刻度是整数并盖住最大值", () => {
    for (const max of [1, 4.4, 59, 81, 900]) {
      const t = ticks(max);
      expect(t.at(-1)).toBeGreaterThanOrEqual(max);
      expect(t.length).toBeLessThanOrEqual(5);
    }
  });
});

describe("快捷键", () => {
  const e = (code: string, mods: Partial<KeyboardEvent> = {}) => ({ code, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...mods });
  it("需要一个有效的修饰键", () => {
    expect(fromEvent(e("ControlLeft", { ctrlKey: true }))).toBeNull();
    expect(fromEvent(e("KeyV", { shiftKey: true }))).toBe("weak");
    expect(fromEvent(e("KeyV", { ctrlKey: true, metaKey: true }))).toEqual({ keys: "Control+Super+KeyV" });
    expect(toCaps("Control+Super+KeyV")).toEqual(["⌃", "⌘", "V"]);
  });
});

it("两种语言的每条文案都不为空", () => {
  for (const lang of ["zh", "en"] as const) {
    for (const v of Object.values(texts(lang))) expect(typeof v === "function" || v.length > 0).toBe(true);
    expect(failureText(lang, "screen", "serviceOff")).toBeTruthy();
    expect(reasonText(lang, "direct")).toBeTruthy();
    expect(errorText(lang, { type: "invalid", field: "host" })).toBeTruthy();
  }
});

it("示例数据覆盖主进程会推送的消息", async () => {
  const b = demoBridge("wired");
  const got: Push[] = [];
  await b.attach((p) => got.push(p));
  expect(got.map((p) => p.body.type)).toEqual(["navigate", "snapshot"]);
});
