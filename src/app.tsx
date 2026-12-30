import { cn } from "cn";
import { useCallback, useEffect, useState } from "react";
import { Sidebar } from "./components/sidebar";
import { Button } from "./components/ui/button";
import { bridge } from "./lib/bridge";
import type { Page, PushBody } from "./lib/contract";
import { connect, useLive, useSnapshot } from "./lib/live";
import { useLang, useT } from "./lib/text";
import { resolve, run, useUi } from "./lib/ui";
import { AboutPage } from "./pages/about";
import { AllPage } from "./pages/all";
import { DevicePage } from "./pages/device";
import { DetailsPage, DiagnosePage } from "./pages/diagnose";
import { FindPage } from "./pages/find";
import { InfoPage, MorePage, PortsPage } from "./pages/more";
import { AdvancedPage, SettingsPage } from "./pages/settings";

function onEvent(body: Exclude<PushBody, { type: "snapshot" }>) {
  useUi.getState().go(body.page, body.device);
}

export function App() {
  const { status, snapshot } = useLive();
  const t = useT();
  const lang = useLang();
  useEffect(() => {
    void connect(onEvent);
  }, []);
  useEffect(() => {
    document.documentElement.lang = lang === "zh" ? "zh-CN" : "en";
  }, [lang]);
  if (snapshot) return <Window />;
  return (
    <div data-tauri-drag-region className="grid h-full place-items-center">
      {status === "failed" && (
        <div role="alert" className="flex flex-col items-center gap-3">
          {t.loadFailed}
          <Button onClick={() => void connect(onEvent)}>{t.tryAgain}</Button>
        </div>
      )}
    </div>
  );
}

function useVisible() {
  const [visible, setVisible] = useState(() => document.visibilityState === "visible");
  useEffect(() => {
    const update = () => setVisible(document.visibilityState === "visible");
    document.addEventListener("visibilitychange", update);
    return () => document.removeEventListener("visibilitychange", update);
  }, []);
  return visible;
}

function Window() {
  const s = useSnapshot();
  const ui = useUi();
  const visible = useVisible();
  const [routesOpen, setRoutesOpen] = useState(false);
  const { page, device } = resolve(ui.page, ui.device, s);
  const sub = page === ui.page || page === "device" ? ui.sub : null;
  const id = device?.config.id ?? null;

  // 只在看得见、而且需要的页面采样。最小化或切走即停。
  const sampled = visible && id && (page === "diagnose" || (page === "device" && sub === "more" && routesOpen)) ? id : null;
  const service = page === "diagnose" ? ui.service : "screen";
  const viewing = visible && page === "device" ? id : null;
  const nearby = visible && page === "find";
  useEffect(() => {
    void run({ type: "watch", device: sampled, viewing, service, nearby });
  }, [sampled, viewing, service, nearby]);

  useEffect(() => {
    void bridge().remember(page, id).catch(() => {});
  }, [page, id]);

  const routes = useCallback((open: boolean) => setRoutesOpen(open), []);
  const first = page === "find" && s.devices.length === 0;

  let body;
  if (page === "find") body = <FindPage />;
  else if (page === "all") body = <AllPage />;
  else if (page === "settings") body = sub === "advanced" ? <AdvancedPage /> : <SettingsPage />;
  else if (page === "about") body = <AboutPage />;
  else if (!device) body = <FindPage />;
  else if (page === "diagnose") body = sub === "details" ? <DetailsPage d={device} /> : <DiagnosePage d={device} />;
  else if (sub === "more") body = <MorePage key={id} d={device} onRoutesOpen={routes} />;
  else if (sub === "info") body = <InfoPage key={id} d={device} />;
  else if (sub === "ports" && device.tunnel) body = <PortsPage d={device} tunnel={device.tunnel} />;
  else body = <DevicePage key={id} d={device} />;

  return (
    <div className="flex h-full">
      {!first && <Sidebar page={page} device={id} />}
      <div className="relative min-w-0 flex-1">
        {body}
        <div data-tauri-drag-region className="absolute inset-x-0 top-0 h-7" />
        <Notice page={page} />
      </div>
    </div>
  );
}

function Notice({ page }: { page: Page }) {
  const notice = useUi((u) => u.notice);
  const [shown, setShown] = useState(false);
  // 换页时收起旧提示。放在前面：换页的同时给出的新提示仍要显示。
  useEffect(() => setShown(false), [page]);
  useEffect(() => {
    if (!notice) return;
    setShown(true);
    const timer = setTimeout(() => setShown(false), notice.bad ? 5_000 : 1_800);
    return () => clearTimeout(timer);
  }, [notice]);
  return (
    <div role="status" className="pointer-events-none absolute inset-x-0 bottom-4 flex justify-center">
      {notice && (
        <div className={cn("rounded-full border border-edge bg-popover px-4 py-1.5 shadow-lg transition-opacity duration-200", shown ? "opacity-100" : "opacity-0", notice.bad && "text-attention-text")}>
          {shown ? notice.text : ""}
        </div>
      )}
    </div>
  );
}
