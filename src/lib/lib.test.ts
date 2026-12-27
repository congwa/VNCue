import { base, demoBridge, device } from "@/dev/demo";
import { setBridge } from "./bridge";
import type { Command, CommandError, Point, Push } from "./contract";
import { errorText, failureText, reasonText, texts } from "./i18n";
import { getSnapshot, receiver, resetLive } from "./live";
import { saveDraft } from "./save";
import { runs, silences, ticks, toSeries } from "./series";
import { fromEvent, toCaps } from "./shortcut";
import { isDirty, merge, openDraft, resolve, toDraft, useUi } from "./ui";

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

describe("草稿合并", () => {
  const d = device("a", "A", "usb", 1);
  const draft = openDraft(d);
  const mine = { ...draft, value: { ...draft.value, name: "我的" } };
  it("互不相干的修改自动合并", () => {
    const { value, conflicts } = merge(mine, { ...draft.base, sshUser: "sam" });
    expect(conflicts).toEqual([]);
    expect(value).toMatchObject({ name: "我的", sshUser: "sam" });
  });
  it("同一字段两边都改过才算冲突，输入仍保留", () => {
    const { value, conflicts } = merge(mine, { ...draft.base, name: "别处" });
    expect(conflicts).toEqual(["name"]);
    expect(value.name).toBe("我的");
    expect(merge(mine, { ...draft.base, name: "我的" }).conflicts).toEqual([]);
  });
  it("改回原样就不算有改动", () => {
    expect(isDirty(draft)).toBe(false);
    expect(isDirty(mine)).toBe(true);
    expect(isDirty({ ...draft, value: toDraft(d.config) })).toBe(false);
  });
  it("只有用户要求时才提交“设为默认”，合并后仍然保留", async () => {
    const star = device("a", "A", "usb", 1, { isDefault: true });
    const save = async (change: Partial<typeof draft.value>) => {
      const sent: Extract<Command, { type: "saveDevice" }>[] = [];
      setBridge({
        ...demoBridge("wired"),
        run: async (c) => {
          if (c.type !== "saveDevice") return;
          sent.push(c);
          if (c.baseRev !== 1) throw { type: "conflict", current: { ...star.config, rev: 1, sshUser: "sam" } } satisfies CommandError;
        },
      });
      const opened = openDraft(star);
      useUi.getState().setDraft("a", { ...opened, rev: 0, value: { ...opened.value, ...change } });
      expect(await saveDraft("a")).toBeNull();
      return sent.map((c) => c.draft);
    };
    expect(await save({ name: "我的" })).toMatchObject([{ makeDefault: false }, { name: "我的", sshUser: "sam", makeDefault: false }]);
    expect(await save({ makeDefault: true })).toMatchObject([{ makeDefault: true }, { sshUser: "sam", makeDefault: true }]);
  });
  it("保存途中又改了内容时，只留下还没保存的部分", async () => {
    for (const fresh of [true, false]) {
      const d = device("a", "A", "usb", 1);
      const show = (config: typeof d.config) => receiver(() => {}, () => {})({ window: 1, seq: 1, body: { type: "snapshot", snapshot: base({ devices: [{ ...d, config }] }) } });
      show(d.config);
      const type = (change: Partial<typeof draft.value>) => {
        const now = useUi.getState().drafts.a ?? openDraft(d);
        useUi.getState().setDraft("a", { ...now, value: { ...now.value, ...change } });
      };
      const sent: string[] = [];
      let rev = d.config.rev;
      let saved = d.config;
      setBridge({
        ...demoBridge("wired"),
        run: async (c) => {
          if (c.type !== "saveDevice") return;
          if (c.baseRev !== rev) throw { type: "conflict", current: saved } satisfies CommandError;
          // 主进程会去掉多余的空格。
          saved = { ...d.config, rev: ++rev, name: c.draft.name.trim(), sshUser: c.draft.sshUser || null };
          sent.push(`${c.draft.name}/${c.draft.sshUser}/${c.draft.makeDefault}`);
          if (sent.length === 1) type({ sshUser: "sam" });
          if (fresh) show(saved);
        },
      });
      type({ name: "工作室 ", makeDefault: true });
      expect(await saveDraft("a")).toBeNull();
      expect(useUi.getState().drafts.a?.value).toMatchObject({ sshUser: "sam", makeDefault: false });
      expect(await saveDraft("a")).toBeNull();
      expect(useUi.getState().drafts.a).toBeUndefined();
      expect(saved).toMatchObject({ name: "工作室", sshUser: "sam" });
      expect(sent.at(-1)).toMatch(/sam\/false$/);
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
