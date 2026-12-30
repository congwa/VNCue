// 由 crates/vncue-core/src/contract.rs 从 text.rs 生成，请勿手动修改。

export const shared = {
  "en": {
    "continueOn": {
      "ethernet": "Continue on Ethernet",
      "other": "Continue on Other Network",
      "tailscale": "Continue on Tailscale",
      "thunderbolt": "Continue on Thunderbolt Bridge",
      "usb": "Continue on USB Direct",
      "wifi": "Continue on Wi‑Fi"
    },
    "failures": {
      "files": {
        "appFailed": "Shared Folders didn’t open",
        "canceled": "Canceled",
        "checkWindow": "Check the original window first",
        "chosenDown": "The selected route is unavailable",
        "identityChanged": "The SSH fingerprint doesn’t match the saved one",
        "identityUnknown": "Several Macs share this name. Choose yours first",
        "manualOnly": "Only a link-local IPv6 address is available. Copy it and connect manually",
        "needsWire": "No cable connected",
        "noRoute": "No route available",
        "routeMismatch": "The active route differs from the selected route",
        "serviceOff": "Shared Folders is off on the other Mac",
        "silent": "The other Mac didn’t respond",
        "wireTimeout": "Wired connection not ready"
      },
      "screen": {
        "appFailed": "Screen Sharing didn’t open",
        "canceled": "Canceled",
        "checkWindow": "Check the original window first",
        "chosenDown": "The selected route is unavailable",
        "identityChanged": "The SSH fingerprint doesn’t match the saved one",
        "identityUnknown": "Several Macs share this name. Choose yours first",
        "manualOnly": "Only a link-local IPv6 address is available. Copy it and connect manually",
        "needsWire": "No cable connected",
        "noRoute": "No direct connection available",
        "routeMismatch": "The active route differs from the selected route",
        "serviceOff": "Screen Sharing is off on the other Mac",
        "silent": "The other Mac didn’t respond",
        "wireTimeout": "Check the cable and retry the direct connection"
      },
      "ssh": {
        "appFailed": "SSH didn’t open",
        "canceled": "Canceled",
        "checkWindow": "Check the original window first",
        "chosenDown": "The selected route is unavailable",
        "identityChanged": "The SSH fingerprint doesn’t match the saved one",
        "identityUnknown": "Several Macs share this name. Choose yours first",
        "manualOnly": "Only a link-local IPv6 address is available. Copy it and connect manually",
        "needsWire": "No cable connected",
        "noRoute": "No route available",
        "routeMismatch": "The active route differs from the selected route",
        "serviceOff": "SSH is off on the other Mac",
        "silent": "The other Mac didn’t respond",
        "wireTimeout": "Wired connection not ready"
      }
    },
    "links": {
      "ethernet": "Ethernet",
      "other": "Other Network",
      "tailscale": "Tailscale",
      "thunderbolt": "Thunderbolt Bridge",
      "usb": "USB Direct",
      "wifi": "Wi‑Fi"
    },
    "reasons": {
      "chosen": "Route chosen by you",
      "chosenDown": "The selected route is unavailable",
      "direct": "Wired: direct link comes first",
      "identifying": "Identifying routes",
      "needsWire": "Wired only: no cable connected",
      "noPath": "No route available",
      "otherNetwork": "Other network: type unknown",
      "serviceSilent": "Found, but not responding",
      "tailscale": "Tailscale: local network unavailable",
      "wifiNoWire": "Wi‑Fi: no cable connected",
      "wifiWireDown": "Wi‑Fi: wired link is down",
      "wired": "Wired: no direct link"
    },
    "services": {
      "files": "Shared Folders",
      "screen": "Screen Sharing",
      "ssh": "SSH"
    },
    "tunnelProblems": {
      "denied": "The pairing is no longer valid. Pair again",
      "hostKey": "The other Mac’s host key has changed. Make sure it’s the same Mac, then pair again",
      "loginOff": "Remote Login is off on both Macs. Turn it on for either one",
      "version": "The VNCue versions aren’t compatible. Update both Macs"
    },
    "tunnelStates": {
      "backoff": "Retrying Soon",
      "blocked": "Needs Attention",
      "connecting": "Connecting",
      "off": "Off",
      "switching": "Switching Routes",
      "up": "Connected",
      "waiting": "Waiting"
    },
    "useNow": {
      "ethernet": "Use Ethernet Now",
      "other": "Use Other Network Now",
      "tailscale": "Use Tailscale Now",
      "thunderbolt": "Use Thunderbolt Bridge Now",
      "usb": "Use USB Direct Now",
      "wifi": "Use Wi‑Fi Now"
    },
    "useOnce": {
      "ethernet": "Use Ethernet This Time",
      "other": "Use Other Network This Time",
      "tailscale": "Use Tailscale This Time",
      "thunderbolt": "Use Thunderbolt Bridge This Time",
      "usb": "Use USB Direct This Time",
      "wifi": "Use Wi‑Fi This Time"
    },
    "words": {
      "automatic": "Automatic",
      "confirmClosed": "I Closed the Window, Reconnect",
      "copyAddress": "Copy Address",
      "devServices": "Dev Servers",
      "handedOff": "Sent to Screen Sharing",
      "identifying": "Identifying",
      "inUse": "Network Connected",
      "localNetwork": "Local Network",
      "needsAttention": "Needs Attention",
      "notConnected": "Not Connected",
      "offline": "Offline",
      "open": "Open",
      "openScreen": "Open Screen Sharing",
      "openWhenReady": "Open When Connected",
      "openWhenWired": "Open When Plugged In",
      "opening": "Opening…",
      "pair": "Pair",
      "recover": "Restore Screen Sharing",
      "returnToScreen": "View Screen Sharing",
      "route": "Route",
      "searchAgain": "Search Again",
      "sharedFolders": "Shared Folders",
      "sshTerminal": "SSH Terminal",
      "tryAgain": "Try Again",
      "verifyFingerprint": "Verify Fingerprint…",
      "waiting": "Stop Waiting",
      "whichOne": "Choose Which Mac…",
      "wiredOnly": "Wired Only"
    }
  },
  "zh": {
    "continueOn": {
      "ethernet": "用 有线网 继续",
      "other": "用 其他网络 继续",
      "tailscale": "用 Tailscale 继续",
      "thunderbolt": "用 雷雳网桥 继续",
      "usb": "用 USB 直连 继续",
      "wifi": "用 Wi‑Fi 继续"
    },
    "failures": {
      "files": {
        "appFailed": "共享文件夹没有打开",
        "canceled": "已取消",
        "checkWindow": "请先查看原窗口",
        "chosenDown": "指定的线路不可用",
        "identityChanged": "SSH 指纹和保存的不一样，请先核对",
        "identityUnknown": "有同名设备，请先选是哪一台",
        "manualOnly": "只有 IPv6 链路本地地址，请复制地址后手动连接",
        "needsWire": "没插线",
        "noRoute": "没有可用线路",
        "routeMismatch": "实际线路与所选线路不同",
        "serviceOff": "对方没有打开共享文件夹",
        "silent": "对方没有回应",
        "wireTimeout": "有线还没准备好"
      },
      "screen": {
        "appFailed": "屏幕共享没有打开",
        "canceled": "已取消",
        "checkWindow": "请先查看原窗口",
        "chosenDown": "指定的线路不可用",
        "identityChanged": "SSH 指纹和保存的不一样，请先核对",
        "identityUnknown": "有同名设备，请先选是哪一台",
        "manualOnly": "只有 IPv6 链路本地地址，请复制地址后手动连接",
        "needsWire": "没插线",
        "noRoute": "未找到可用的直连",
        "routeMismatch": "实际线路与所选线路不同",
        "serviceOff": "对方没有打开屏幕共享",
        "silent": "对方没有回应",
        "wireTimeout": "直连尚未恢复，请检查线缆后重试"
      },
      "ssh": {
        "appFailed": "SSH 没有打开",
        "canceled": "已取消",
        "checkWindow": "请先查看原窗口",
        "chosenDown": "指定的线路不可用",
        "identityChanged": "SSH 指纹和保存的不一样，请先核对",
        "identityUnknown": "有同名设备，请先选是哪一台",
        "manualOnly": "只有 IPv6 链路本地地址，请复制地址后手动连接",
        "needsWire": "没插线",
        "noRoute": "没有可用线路",
        "routeMismatch": "实际线路与所选线路不同",
        "serviceOff": "对方没有打开 SSH",
        "silent": "对方没有回应",
        "wireTimeout": "有线还没准备好"
      }
    },
    "links": {
      "ethernet": "有线网",
      "other": "其他网络",
      "tailscale": "Tailscale",
      "thunderbolt": "雷雳网桥",
      "usb": "USB 直连",
      "wifi": "Wi‑Fi"
    },
    "reasons": {
      "chosen": "你指定的线路",
      "chosenDown": "指定的线路不可用",
      "direct": "已选有线，直连优先",
      "identifying": "正在识别线路",
      "needsWire": "仅限有线，没有插线",
      "noPath": "没有可用线路",
      "otherNetwork": "已选其他网络，类型无法确认",
      "serviceSilent": "找到了对方，但没回应",
      "tailscale": "已选 Tailscale，局域网不可用",
      "wifiNoWire": "已选 Wi‑Fi，没有插线",
      "wifiWireDown": "已选 Wi‑Fi，有线不通",
      "wired": "已选有线，没有直连"
    },
    "services": {
      "files": "共享文件夹",
      "screen": "屏幕共享",
      "ssh": "SSH"
    },
    "tunnelProblems": {
      "denied": "配对已失效，请重新配对",
      "hostKey": "对方的主机公钥和配对时不同。确认是同一台 Mac 后重新配对",
      "loginOff": "两台都没有打开远程登录，在任意一台打开即可",
      "version": "两台 Mac 上的 VNCue 版本不兼容，请都更新到最新版"
    },
    "tunnelStates": {
      "backoff": "稍后重试",
      "blocked": "要处理",
      "connecting": "正在连接",
      "off": "已关闭",
      "switching": "正在换线路",
      "up": "已连通",
      "waiting": "等待连接"
    },
    "useNow": {
      "ethernet": "现在用 有线网",
      "other": "现在用 其他网络",
      "tailscale": "现在用 Tailscale",
      "thunderbolt": "现在用 雷雳网桥",
      "usb": "现在用 USB 直连",
      "wifi": "现在用 Wi‑Fi"
    },
    "useOnce": {
      "ethernet": "这次用 有线网",
      "other": "这次用 其他网络",
      "tailscale": "这次用 Tailscale",
      "thunderbolt": "这次用 雷雳网桥",
      "usb": "这次用 USB 直连",
      "wifi": "这次用 Wi‑Fi"
    },
    "words": {
      "automatic": "自动选择",
      "confirmClosed": "已关闭原窗口，重新连接",
      "copyAddress": "复制地址",
      "devServices": "开发服务",
      "handedOff": "已交给屏幕共享",
      "identifying": "识别中",
      "inUse": "网络已连接",
      "localNetwork": "本地网络",
      "needsAttention": "要处理",
      "notConnected": "未连接",
      "offline": "离线",
      "open": "打开",
      "openScreen": "打开屏幕共享",
      "openWhenReady": "接好后自动打开",
      "openWhenWired": "插线后自动打开",
      "opening": "正在打开…",
      "pair": "配对",
      "recover": "恢复屏幕共享",
      "returnToScreen": "查看屏幕共享",
      "route": "线路",
      "searchAgain": "重新查找",
      "sharedFolders": "共享文件夹",
      "sshTerminal": "SSH 终端",
      "tryAgain": "再试一次",
      "verifyFingerprint": "核对指纹…",
      "waiting": "停止等待",
      "whichOne": "选是哪一台…",
      "wiredOnly": "仅限有线"
    }
  }
};
