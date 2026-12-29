# 发布流程

推送 `v*` 标签后，[release.yml](../.github/workflows/release.yml) 依次核对版本号、运行全部测试、打包、创建 GitHub Release、发布到 npm。配置了更新签名密钥时，也一并提供应用内更新。Release 里的安装镜像和 npm 包里的应用来自同一次构建。

同一个版本号在 npm 上只能使用一次，无法覆盖。

## 首次设置

GitHub Actions 通过 npm 的可信发布（Trusted Publishing）认证，仓库里不保存令牌。在本机设置一次即可，需要 npm 11.15 或更高版本，并且 npm 账号已开启两步验证：

```bash
npm login
```

```bash
npm trust github @cong_wa/vncue --file release.yml --repo congwa/VNCue --allow-publish
```

它只允许 `congwa/VNCue` 的 `release.yml` 发布这个包。**设置后两天内要成功发布一次，否则设置会失效**，所以请在准备发布新版本时再运行。成功发布一次后长期有效。

用 `npm trust list @cong_wa/vncue` 查看现有设置。

## 应用内更新

不配置也能发布，用户就用 npm 或安装镜像升级。配置后，应用每天检查一次，并在后台下载新版本。设置一次即可：

1. 在本机生成一对签名密钥，按提示设置密码：

   ```bash
   pnpm tauri signer generate -w ~/.tauri/vncue.key
   ```

2. 在 GitHub 仓库的 Settings › Secrets and variables › Actions 里添加：

   | 位置 | 名称 | 内容 |
   |---|---|---|
   | Secrets | `TAURI_SIGNING_PRIVATE_KEY` | `~/.tauri/vncue.key` 的内容 |
   | Secrets | `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | 刚才设置的密码 |
   | Variables | `VNCUE_UPDATE_PUBKEY` | `~/.tauri/vncue.key.pub` 的内容 |
   | Variables | `VNCUE_UPDATE_URL` | `https://github.com/congwa/VNCue/releases/latest/download/latest.json` |

之后发布的版本会带上更新源，Release 里多出更新包、签名和清单 `latest.json`。预发布版本不会推给正式版的用户。

- 私钥另外备份一份，不要提交到仓库。丢了就无法再给已安装的版本推送更新，用户只能手动升级一次。
- 四项要一起配置。签名密钥只在推送版本标签时交给构建，平时的 CI 拿不到。
- 已经发布的版本没有更新源，用户要先手动升级到第一个带更新源的版本。

## 每次发布

1. 平时把改动写在 [CHANGELOG.md](../CHANGELOG.md) 的“未发布”下面，发布说明直接取自这里。
2. 切换到 `main` 并同步，然后运行：

   ```bash
   node scripts/release.mjs 0.1.1
   ```

它更新 `package.json`、`Cargo.toml`、`Cargo.lock` 的版本号和变更日志，提交、打标签并推送。带有 `-` 的版本（例如 `0.2.0-beta.1`）作为预发布版本，在 npm 上使用 `next` 标签，不影响默认安装的版本。

## 中途失败

- **没有分到机器**：GitHub 的 Mac 机器不够时，任务排队约 15 分钟就会被取消。[rerun.yml](../.github/workflows/rerun.yml) 会自动重跑，最多 19 次，连同第一次合计可等待约 5 小时。测试或打包真正失败时不会重跑。
- **发布到 npm 失败**：多半是可信发布没有设置或已经失效。设置好后，在 GitHub Actions 里只重跑失败的任务。已经发布的版本会跳过。
- **测试失败**：还没有发布任何内容。修好后换一个新的版本号再发布。

## 本地检查

```bash
pnpm package
```

```bash
node npm/test.mjs --launch
```

测试在临时目录里走一遍安装、打开、更新和移除，不访问 npm。加 `--launch` 时会用临时的用户目录真的打开一次应用。
