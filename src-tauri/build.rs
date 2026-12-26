fn main() {
    // 只有列在这里的命令受权限清单管理，未授权的窗口无法调用。
    let commands =
        tauri_build::AppManifest::new().commands(&["attach", "resync", "run", "report", "save_report", "set_dirty", "remember", "close"]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(commands)).expect("构建清单");
}
