import type { CommandError, Device, DeviceDraft } from "./contract";
import { getSnapshot, subscribe } from "./live";
import { run, useUi } from "./ui";

const toDraft = (d: Device): DeviceDraft => ({
  name: d.name,
  route: d.route,
  makeDefault: false,
  sshUser: d.sshUser ?? "",
  sshPort: d.sshPort,
  share: d.share ?? "",
  tailnet: d.tailnet,
  tailnetOff: d.tailnetOff,
});

/** 保存改动的那一项。别处同时改过别的项时，以最新的为底再存，互不覆盖。 */
export async function saveDevice(device: Device, change: Partial<DeviceDraft>): Promise<CommandError | null> {
  let base = getSnapshot()?.devices.find((d) => d.config.id === device.id)?.config ?? device;
  for (let i = 0; ; i++) {
    const error = await run({ type: "saveDevice", device: base.id, baseRev: base.rev, draft: { ...toDraft(base), ...change } });
    if (error?.type !== "conflict" || i === 3) return error;
    base = error.current;
  }
}

/** 添加并打开，然后转到它的页面。 */
export async function addDevice(command: { type: "addDevice"; host: string } | { type: "addManual"; host: string; name: string }): Promise<CommandError | null> {
  const ids = () => getSnapshot()?.devices.map((d) => d.config.id) ?? [];
  const before = new Set(ids());
  let stop = () => {};
  const show = () => {
    const added = ids().find((id) => !before.has(id));
    if (!added) return false;
    stop();
    useUi.getState().go("device", added);
    return true;
  };
  // 命令的结果和新的快照不知道哪个先到。
  stop = subscribe(show);
  const error = await run(command);
  if (error) stop();
  return error;
}
