import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { App } from "./app";
import { demoBridge, type Fake, scenes } from "./dev/demo";
import { setBridge } from "./lib/bridge";
import { errorText, failureText, pairErrorText } from "./lib/i18n";

async function open(scene: string, prepare?: (b: Fake) => void) {
  const fake = demoBridge(scene);
  prepare?.(fake);
  setBridge(fake);
  render(<App />);
  await waitFor(() => expect(document.querySelector("main")).not.toBeNull());
  return { fake, user: userEvent.setup() };
}
const button = (name: string | RegExp) => screen.getByRole("button", { name });

describe("连接", () => {
  it("一次点击就打开屏幕共享", async () => {
    const { fake, user } = await open("wired");
    await user.click(button("打开屏幕共享"));
    expect(fake.sent).toEqual([{ type: "connect", device: "mac-mini", service: "screen", via: { kind: "best" } }]);
  });

  it("失败时说明原因并给出备选", async () => {
    const { user } = await open("failed");
    expect(screen.getByText("对方没有打开屏幕共享")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "复制地址" })).toBeNull();
    await user.click(button("查看原因"));
    expect(await screen.findByText(/详细信息/)).toBeTruthy();
  });

  it("离线时不能打开终端，主按钮改为重新查找", async () => {
    await open("offline");
    expect((button("SSH 终端") as HTMLButtonElement).disabled).toBe(true);
    expect(button("重新查找")).toBeTruthy();
  });

  it("只有屏幕共享没打开时，终端仍然可用", async () => {
    const { user, fake } = await open("failed", (b) => b.update((s) => ({ ...s, devices: s.devices.map((d) => ({ ...d, link: null, services: ["ssh"] })) })));
    expect((button("共享文件夹") as HTMLButtonElement).disabled).toBe(true);
    await user.click(button("SSH 终端"));
    expect(fake.sent.at(-1)).toMatchObject({ type: "connect", service: "ssh" });
  });

  it("终端打不开时说明原因", async () => {
    await open("noSsh");
    expect(screen.getByText(failureText("zh", "ssh", "serviceOff"))).toBeTruthy();
    expect(button("打开屏幕共享")).toBeTruthy();
  });

  it("屏幕共享也没打开时，先说明刚点的终端为什么打不开", async () => {
    await open("failed", (b) => b.update((s) => ({ ...s, devices: s.devices.map((d) => ({ ...d, serviceFailure: { service: "ssh", reason: "silent" } })) })));
    expect(screen.getByText(failureText("zh", "ssh", "silent"))).toBeTruthy();
    expect(screen.queryByText("对方没有打开屏幕共享")).toBeNull();
  });

  it("终端打开过程中显示进度", async () => {
    await open("wired", (b) => b.update((s) => ({ ...s, devices: s.devices.map((d) => ({ ...d, opening: ["ssh"] })) })));
    expect(button("SSH 终端").getAttribute("aria-busy")).toBe("true");
    expect(button("共享文件夹").getAttribute("aria-busy")).toBe("false");
  });

  it("在另一条线路上读到旧指纹时说明情况", async () => {
    const { user, fake } = await open("changed");
    await user.click(button("核对指纹…"));
    // 等模拟的扫描结束，否则剩下的定时器会影响后面的用例。
    await waitFor(() => expect((button("一样") as HTMLButtonElement).disabled).toBe(false));
    act(() => fake.update((s) => ({ ...s, fingerprint: { kind: "found", device: "mac-mini", fingerprint: s.devices[0]!.config.sshFingerprint!, matchesSaved: true, elsewhere: true } })));
    expect(await screen.findByText(/那条线路已经断开/)).toBeTruthy();
  });

  it("指纹变了要先核对，核对后恢复", async () => {
    const { user, fake } = await open("changed");
    const [saved, found] = [...document.querySelectorAll("dd")].map((x) => x.textContent);
    expect(screen.getByText("SSH 指纹变了")).toBeTruthy();
    expect(saved).toMatch(/^SHA256:/);
    expect(found).toMatch(/^SHA256:/);
    expect(found).not.toBe(saved);
    expect(screen.queryByRole("radio")).toBeNull();
    expect(screen.queryByRole("button", { name: "打开屏幕共享" })).toBeNull();
    await user.click(button("核对指纹…"));
    const same = await screen.findByRole("button", { name: "一样" });
    await waitFor(() => expect((same as HTMLButtonElement).disabled).toBe(false));
    await user.click(same);
    expect(fake.sent.at(-1)).toEqual({ type: "trustFingerprint", device: "mac-mini", fingerprint: found });
    expect(await screen.findByRole("button", { name: "打开屏幕共享" })).toBeTruthy();
  });

  it("同名设备由用户确认", async () => {
    const { user, fake } = await open("identity");
    await user.click(screen.getAllByRole("radio")[1]!);
    await user.click(button("就是这台"));
    expect(fake.sent).toEqual([{ type: "confirmIdentity", device: "mac-mini", host: "mac-mini-2.local" }]);
  });
});

describe("隧道", () => {
  const last = (fake: Fake) => fake.sent.at(-1);

  it("在设备页发起配对，进行中可以取消", async () => {
    const { user, fake } = await open("wired");
    await user.click(button("配对"));
    expect(last(fake)).toEqual({ type: "tunnel", action: { kind: "pair", device: "mac-mini", user: null } });
    expect(await screen.findByText("正在登录对方")).toBeTruthy();
    await user.click(button("取消"));
    expect(last(fake)).toEqual({ type: "tunnel", action: { kind: "cancelPair", device: "mac-mini" } });
  });

  it("对方没有 VNCue 时先问，不同意就取消配对", async () => {
    const { user, fake } = await open("pairing");
    const ask = await screen.findByRole("alertdialog");
    await user.click(within(ask).getByRole("button", { name: "取消" }));
    expect(fake.sent).toEqual([{ type: "tunnel", action: { kind: "cancelPair", device: "mac-mini" } }]);
  });

  it("同意后开始安装", async () => {
    const { user, fake } = await open("pairing");
    await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "安装" }));
    expect(fake.sent).toEqual([{ type: "tunnel", action: { kind: "installPeer", device: "mac-mini" } }]);
    expect(await screen.findByText("正在安装到对方")).toBeTruthy();
  });

  it("配对失败时说明原因并能重试", async () => {
    const { user, fake } = await open("pairFailed");
    expect(screen.getByRole("alert").textContent).toBe(pairErrorText("zh", "notVerified"));
    await user.click(button("再试一次"));
    expect(last(fake)).toMatchObject({ action: { kind: "pair" } });
  });

  it("对方没开远程登录时说明在哪里打开，并一直等着", async () => {
    const { user, fake } = await open("pairLogin");
    expect(screen.getByText("在 我的 Mac mini 上打开“远程登录”")).toBeTruthy();
    expect(screen.getByText("系统设置 › 通用 › 共享。打开后自动继续")).toBeTruthy();
    await user.click(button("取消"));
    expect(last(fake)).toEqual({ type: "tunnel", action: { kind: "cancelPair", device: "mac-mini" } });
    expect(button("配对")).toBeTruthy();
  });

  it("没登录成功时在原处填用户名，再继续", async () => {
    const { user, fake } = await open("pairUser");
    const input = screen.getByRole("textbox", { name: "对方的登录用户名" });
    fake.fail = { type: "invalid", field: "user" };
    await user.type(input, "a b{Enter}");
    expect(await screen.findByText("用户名不对")).toBeTruthy();
    await user.clear(input);
    await user.type(input, "studio");
    await user.click(button("继续"));
    expect(last(fake)).toEqual({ type: "tunnel", action: { kind: "pair", device: "mac-mini", user: "studio" } });
  });

  it("配对刚完成时告诉用户怎么传文件，再打开时不重复", async () => {
    const { fake, user } = await open("tunnel", (b) => b.update((s) => ({ ...s, devices: s.devices.map((d) => ({ ...d, pairing: { step: "verifying", error: null } })) })));
    const hint = "已配对。把文件拖到菜单栏图标，就能传过去";
    act(() => fake.update((s) => ({ ...s, devices: s.devices.map((d) => ({ ...d, pairing: null })) })));
    expect(await screen.findByText(hint)).toBeTruthy();
    await user.click(button("设置"));
    await user.click(button(/^我的 Mac mini/));
    expect(screen.queryByText(hint)).toBeNull();
  });

  it("对方的开发服务点一下就打开，按住 ⌥ 复制地址", async () => {
    const { user, fake } = await open("tunnel");
    await user.click(button("打开 vite 5173"));
    expect(last(fake)).toEqual({ type: "tunnel", action: { kind: "open", device: "mac-mini", offer: "port-5173" } });
    await user.keyboard("{Alt>}");
    await user.click(button("打开 node 3000"));
    await user.keyboard("{/Alt}");
    expect(last(fake)).toMatchObject({ action: { kind: "copy", offer: "port-3000" } });
    expect(await screen.findByText("已复制")).toBeTruthy();
  });

  it("网页开发服务由一个开关决定，其他端口逐个打开", async () => {
    const { user, fake } = await open("tunnel");
    await user.click(button("更多"));
    const web = screen.getByRole("switch", { name: "对方可以使用网页开发服务" });
    expect(web.getAttribute("aria-checked")).toBe("true");
    await user.click(button(/^其他端口/));
    expect(screen.queryByText("node 3000")).toBeNull();
    await user.click(screen.getByRole("switch", { name: "对方可以使用postgres 5432" }));
    expect(last(fake)).toEqual({ type: "tunnel", action: { kind: "allow", device: "mac-mini", port: 5432, program: "postgres", on: true } });
    await user.click(button("返回"));
    expect(button(/^其他端口/).textContent).toContain("postgres 5432");
    await user.click(screen.getByRole("switch", { name: "对方可以使用网页开发服务" }));
    expect(last(fake)).toEqual({ type: "tunnel", action: { kind: "web", device: "mac-mini", on: false } });
    await user.click(button(/^其他端口/));
    expect(screen.getByText("node 3000")).toBeTruthy();
  });

  it("重连的两项授权互相独立，且不改变文件接收", async () => {
    const { user, fake } = await open("tunnel");
    await user.click(button("更多"));
    for (const [name,kind] of [["到期后自动重连","autoReconnect"],["允许对方到期后重连","allowReconnect"]] as const) {
      const toggle = screen.getByRole("switch", {name});
      expect(toggle.getAttribute("aria-checked")).toBe("false");
      await user.click(toggle);
      expect(last(fake)).toEqual({type:"tunnel",action:{kind,device:"mac-mini",on:true}});
    }
    const receive = screen.getByRole("switch", { name: "拖文件过来" });
    expect(receive.getAttribute("aria-checked")).toBe("true");
    await user.click(receive);
    expect(last(fake)).toEqual({ type: "tunnel", action: { kind: "receive", device: "mac-mini", on: false } });
  });

  it("解除配对要先确认", async () => {
    const { user, fake } = await open("tunnel");
    await user.click(button("更多"));
    await user.click(button("解除配对…"));
    expect(fake.sent.some((c) => c.type === "tunnel")).toBe(false);
    await user.click(await screen.findByRole("button", { name: "解除" }));
    expect(last(fake)).toEqual({ type: "tunnel", action: { kind: "unpair", device: "mac-mini" } });
  });

  it("配对失效时在设备页和诊断页都说明，并能重新配对", async () => {
    const { user, fake } = await open("tunnelBlocked");
    expect(screen.getByText("配对已失效，请重新配对")).toBeTruthy();
    await user.click(button("重新配对"));
    expect(last(fake)).toMatchObject({ action: { kind: "pair" } });
  });
});

describe("首次使用", () => {
  it("打开就在找，不用先点", async () => {
    const { fake } = await open("first");
    expect(await screen.findByText("正在查找")).toBeTruthy();
    expect(screen.getByText(/系统设置 › 通用 › 共享/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "查找" })).toBeNull();
    expect(fake.sent).toEqual([]);
  });

  it("找到一台时点一次就添加并打开", async () => {
    const { user, fake } = await open("found");
    expect(screen.getByText("以后点菜单栏图标就能连，登录时自动启动")).toBeTruthy();
    await user.click(button("打开屏幕共享"));
    expect(fake.sent).toEqual([{ type: "addDevice", host: "mac-mini.local" }]);
    expect(await screen.findByRole("button", { name: "SSH 终端" })).toBeTruthy();
  });

  it("不是这台就接着找", async () => {
    const { user } = await open("found");
    await user.click(button("不是这台"));
    expect(await screen.findByText("正在查找")).toBeTruthy();
  });

  it("找到几台时点哪一行就打开哪一台", async () => {
    const { user, fake } = await open("list");
    expect(screen.getByText("打开哪一台？")).toBeTruthy();
    await user.click(button(/书房 iMac/));
    expect(fake.sent).toEqual([{ type: "addDevice", host: "study-imac.local" }]);
    expect(await screen.findByRole("heading", { name: "书房 iMac" })).toBeTruthy();
  });

  it("没有权限时给出系统设置入口", async () => {
    const { user, fake } = await open("denied");
    await user.click(button("打开系统设置"));
    expect(fake.sent).toEqual([{ type: "openPrivacySettings" }]);
  });

  it("手动添加出错时原处提示，输入保留", async () => {
    const { user } = await open("denied", (b) => (b.fail = { type: "invalid", field: "host" }));
    await user.click(button("手动添加"));
    await user.type(screen.getByLabelText("主机名或地址"), "a b");
    await user.click(button("打开屏幕共享"));
    expect(await screen.findByText("主机名或地址不对")).toBeTruthy();
    expect((screen.getByLabelText("主机名或地址") as HTMLInputElement).value).toBe("a b");
  });
});

describe("编辑设备", () => {
  it("改完不用点保存，换页也不会丢", async () => {
    const { user, fake } = await open("wired");
    await user.click(button("更多"));
    const input = screen.getByLabelText("名称");
    await user.clear(input);
    await user.type(input, "工作室");
    await user.click(button("诊断"));
    await waitFor(() => expect(fake.snapshot().devices[0]!.config.name).toBe("工作室"));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("停下来就保存，输入框里的内容不动", async () => {
    const { user, fake } = await open("wired");
    await user.click(button("更多"));
    const input = screen.getByLabelText("名称") as HTMLInputElement;
    await user.type(input, " 二号 ");
    await waitFor(() => expect(fake.snapshot().devices[0]!.config.name).toContain("二号"), { timeout: 2_000 });
    expect(input.value).toBe("我的 Mac mini 二号 ");
    expect(document.activeElement).toBe(input);
  });

  it("平时不用填的收在连接信息里，写明自动采用的值", async () => {
    const { user, fake } = await open("tunnel");
    await user.click(button("更多"));
    await user.click(button(/^连接信息.*自动/));
    const name = screen.getByLabelText("登录用户名") as HTMLInputElement;
    expect(name.placeholder).toBe("自动，me");
    const port = screen.getByLabelText("SSH 端口");
    await user.type(port, "70000{Enter}");
    expect(await screen.findByText(errorText("zh", { type: "invalid", field: "port" }))).toBeTruthy();
    expect(port.getAttribute("aria-invalid")).toBe("true");
    await user.type(port, "{Backspace}{Enter}");
    await waitFor(() => expect(fake.snapshot().devices[0]!.config.sshPort).toBe(7000));
    await user.click(screen.getByRole("combobox", { name: "Tailscale" }));
    await user.click(await screen.findByRole("option", { name: "不使用" }));
    await waitFor(() => expect(fake.snapshot().devices[0]!.config.tailnetOff).toBe(true));
    await user.click(button("返回"));
    expect(button(/^连接信息.*自定/)).toBeTruthy();
  });

  it("移除前先确认", async () => {
    const { user, fake } = await open("wired");
    await user.click(button("更多"));
    await user.click(button("移除…"));
    expect(fake.sent.some((c) => c.type === "remove")).toBe(false);
    await user.click(await screen.findByRole("button", { name: "移除" }));
    expect(fake.sent.at(-1)).toEqual({ type: "remove", device: "mac-mini" });
  });
});

describe("多台设备", () => {
  it("卡片上也说明文件夹为什么打不开", async () => {
    await open("many", (b) => b.update((s) => ({ ...s, devices: s.devices.map((d) => (d.config.id === "study-imac" ? { ...d, serviceFailure: { service: "files", reason: "silent" } } : d)) })));
    const card = screen.getByRole("article", { name: "书房 iMac" });
    expect(within(card).getByText(failureText("zh", "files", "silent"))).toBeTruthy();
  });

  it("同名的设备都写出主机名", async () => {
    const hosts = ["mac-a.local", "mac-b.local"];
    const { user, fake } = await open("many", (b) =>
      b.update((s) => ({
        ...s,
        devices: s.devices.map((d, i) => (i < 2 ? { ...d, alias: hosts[i]!, config: { ...d.config, name: "Mac mini" } } : d)),
        nearby: [{ ...s.nearby[0]!, name: "mac mini", host: "mac-c.local" }],
      })),
    );
    for (const host of hosts) {
      expect(screen.getByRole("article", { name: `Mac mini (${host})` })).toBeTruthy();
      expect(within(screen.getByRole("navigation")).getByText(host)).toBeTruthy();
    }
    // 附近的那台也同名，添加前就能看出是哪一台。
    await user.click(within(screen.getByRole("navigation")).getByRole("button", { name: /mac-c\.local/ }));
    expect(fake.sent.at(-1)).toMatchObject({ type: "addDevice", host: "mac-c.local" });
    // 诊断页切换设备时也一样。
    act(() => fake.push({ type: "navigate", page: "diagnose", device: "mac-mini" }));
    await user.click(await screen.findByRole("button", { name: /切换设备.*mac-a\.local/ }));
    expect(await screen.findByRole("menuitemradio", { name: /mac-b\.local/ })).toBeTruthy();
  });

  it("卡片可直接打开，使用中的排在各自的卡片上", async () => {
    const { user, fake } = await open("many");
    const card = screen.getByRole("article", { name: "Mac Studio" });
    await user.click(within(card).getByRole("button", { name: "打开" }));
    expect(fake.sent[0]).toMatchObject({ type: "connect", device: "mac-studio" });
    expect(screen.getAllByText("使用中")).toHaveLength(1);
    expect(screen.getAllByText("已交给屏幕共享")).toHaveLength(1);
  });

  it("右键可以打开终端和诊断", async () => {
    const { user, fake } = await open("many");
    await user.pointer({ keys: "[MouseRight]", target: screen.getByRole("article", { name: "书房 iMac" }) });
    await user.click(await screen.findByRole("menuitem", { name: "SSH 终端" }));
    expect(fake.sent[0]).toMatchObject({ device: "study-imac", service: "ssh" });
  });

  it("离开诊断页或切换设备时停止上一台的采样", async () => {
    const fake = demoBridge("many");
    const watched: (string | null)[] = [];
    const original = fake.run;
    fake.run = async (c) => {
      if (c.type === "watch") watched.push(c.device);
      return original(c);
    };
    setBridge(fake);
    render(<App />);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "诊断" }));
    await user.click(await screen.findByRole("button", { name: /切换设备/ }));
    await user.click(await screen.findByRole("menuitemradio", { name: /书房 iMac/ }));
    await user.click(button("设置"));
    expect(watched).toEqual([null, "mac-mini", "study-imac", null]);
  });

  it("移除到只剩一台时回到单台布局", async () => {
    const { fake } = await open("many");
    act(() => fake.update((s) => ({ ...s, devices: s.devices.slice(0, 1) })));
    expect(button("查看屏幕共享")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "全部设备" })).toBeNull();
  });
});

describe("诊断与导出", () => {
  it("指纹变了时从诊断页去核对", async () => {
    const { user } = await open("changed");
    await user.click(button("诊断"));
    await user.click(await screen.findByRole("button", { name: "核对指纹…" }));
    expect(await screen.findByText("SSH 指纹变了")).toBeTruthy();
  });

  it("屏幕直连失败只重试屏幕，不建议改用 SSH", async () => {
    const { user, fake } = await open("failed");
    await user.click(button("诊断"));
    const retry = await screen.findByRole("button", { name: "再试一次" });
    expect(screen.queryByRole("button", { name: "改用 SSH" })).toBeNull();
    await user.click(retry);
    expect(fake.sent.at(-1)).toMatchObject({ type: "connect", service: "screen" });
  });

  it("导出前预览，默认不含地址和名称", async () => {
    const { user, fake } = await open("wired");
    await user.click(button("诊断"));
    await user.click(button("导出诊断"));
    expect(await screen.findByText(/169\.254\.x\.x/)).toBeTruthy();
    await user.click(screen.getByRole("checkbox"));
    expect(await screen.findByText(/169\.254\.10\.2/)).toBeTruthy();
    await user.click(button("存储…"));
    expect(fake.calls).toContain("save:true");
    expect(screen.queryByText("没有保存成功")).toBeNull();
  });

  it("诊断文件没有保存成功时提示", async () => {
    const { user, fake } = await open("wired");
    await user.click(button("诊断"));
    await user.click(button("导出诊断"));
    fake.fail = { type: "saveFailed" };
    await user.click(button("存储…"));
    expect(await screen.findByText("没有保存成功")).toBeTruthy();
  });
});

describe("设置", () => {
  it("保存失败回到原来的值，可以再试", async () => {
    const { user, fake } = await open("wired");
    await user.click(button("设置"));
    fake.fail = { type: "saveFailed" };
    await user.click(screen.getByRole("switch", { name: "登录时启动" }));
    expect(await screen.findByText("没有保存成功")).toBeTruthy();
    expect(screen.getByRole("switch", { name: "登录时启动" }).getAttribute("aria-checked")).toBe("false");
    await user.click(button("再试一次"));
    await waitFor(() => expect(screen.getByRole("switch", { name: "登录时启动" }).getAttribute("aria-checked")).toBe("true"));
    expect(screen.queryByText("没有保存成功")).toBeNull();
  });

  it("快捷键冲突时原处提示", async () => {
    const { user, fake } = await open("wired");
    await user.click(button("设置"));
    fake.fail = { type: "shortcutTaken" };
    await user.click(button(/^快捷键/));
    await user.keyboard("{Alt>}{Meta>}k{/Meta}{/Alt}");
    expect(await screen.findByText("已被占用，换一个")).toBeTruthy();
    expect(fake.sent.at(-1)).toEqual({ type: "change", change: { key: "shortcut", value: "Alt+Super+KeyK" } });
  });

  it("切换语言后立即显示英文", async () => {
    const { user } = await open("wired");
    await user.click(button("设置"));
    await user.click(button("高级"));
    await user.click(screen.getByRole("combobox", { name: "语言" }));
    await user.click(await screen.findByRole("option", { name: "English" }));
    expect(await screen.findByRole("heading", { name: "Advanced" })).toBeTruthy();
    expect(document.documentElement.lang).toBe("en");
  });
});

it("每个示例场景都能显示，没有报错", async () => {
  const error = vi.spyOn(console, "error").mockImplementation(() => {});
  for (const name of Object.keys(scenes)) {
    setBridge(demoBridge(name));
    const view = render(<App />);
    await waitFor(() => expect(document.querySelector("main")).not.toBeNull());
    view.unmount();
  }
  expect(error).not.toHaveBeenCalled();
  error.mockRestore();
});

it("连不上主进程时可以重试", async () => {
  const fake = demoBridge("wired");
  const attach = fake.attach;
  fake.attach = async () => Promise.reject({ type: "notAllowed" });
  setBridge(fake);
  render(<App />);
  const retry = await screen.findByRole("button", { name: /再试一次|Try Again/ });
  fake.attach = attach;
  await userEvent.click(retry);
  expect(await screen.findByRole("button", { name: "打开屏幕共享" })).toBeTruthy();
});
