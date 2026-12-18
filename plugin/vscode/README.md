# Lumina 编辑器桥

把 VS Code 接成 Lumina 的外部插件。

## 配置

打开设置，填 `lumina.url`（默认 `ws://localhost:2663`），改成你的服务端地址，例如：

```json
{ "lumina.url": "ws://127.0.0.1:2663" }
```

令牌可选：服务端没配 `PLUGIN_REGISTER_TOKEN` 时不用填。

## 本地构建安装

```sh
cd plugin/vscode
npx --yes @vscode/vsce package --no-dependencies --allow-missing-repository -o lumina-vscode-0.1.0.vsix
code --install-extension lumina-vscode-0.1.0.vsix --force
```