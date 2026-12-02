本地构建安装插件

```sh
npx --yes @vscode/vsce package --no-dependencies --allow-missing-repository -o agent-vscode-0.1.0.vsix
code --install-extension agent-vscode-0.1.0.vsix --force
```