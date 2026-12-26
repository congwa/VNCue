import { cleanup } from "@testing-library/react";
import { afterEach, vi } from "vitest";
import { resetLive } from "@/lib/live";
import { useConflict } from "@/lib/save";
import { useUi } from "@/lib/ui";

// jsdom 没有实现 Radix 需要的这些接口。
Element.prototype.scrollIntoView ??= () => {};
Element.prototype.hasPointerCapture ??= () => false;
Element.prototype.releasePointerCapture ??= () => {};
Element.prototype.setPointerCapture ??= () => {};
vi.stubGlobal(
  "ResizeObserver",
  class {
    observe() {}
    unobserve() {}
    disconnect() {}
  },
);

const initial = useUi.getState();
afterEach(() => {
  cleanup();
  resetLive();
  useUi.setState(initial, true);
  useConflict.setState({ conflict: null });
});
