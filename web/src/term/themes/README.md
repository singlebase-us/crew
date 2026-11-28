# 终端预装主题

一个主题一个文件，格式照 VS Code 颜色主题（`name`、`type`、`colors` 里用 `terminal.*` 键），
由 `../themes.ts` 静态 import、用 `toXtermTheme` 转成 xterm 的配色（PLAN §4.23）。
颜色值从上游文件原样拷贝（固定到下面的 commit），没有凭记忆改写；每个文件的 `$source` 指向上游原文件，
`license` 是上游的许可证。`web/LICENSES.txt` 由 `make web` 从 npm 模块图生成，管不到这些文件，许可证全文放在本文件。

只拷了终端会用到的键：`terminal.*`、`terminalCursor.*`，以及 VS Code 在主题没写终端背景 / 选区时回退用的
`panel.background`、`editor.background`、`editor.selectionBackground`（回退顺序见 `toXtermTheme`）。

| 文件 | 主题 | 上游 | 许可 |
|---|---|---|---|
| `crew-dark.json` / `crew-light.json` | crew Dark / crew Light（默认「跟随界面明暗」的一暗一亮） | 16 色：VS Code `terminalColorRegistry.ts` 的暗 / 亮默认值；选区：VS Code `editor.selectionBackground` 默认值；前景 / 背景是 crew 自己的 `--fg` / `--bg` | MIT，Microsoft |
| `rose-pine.json`、`rose-pine-moon.json`、`rose-pine-dawn.json` | Rosé Pine、Moon、Dawn | [rose-pine/vscode](https://github.com/rose-pine/vscode/tree/d8f5ebe8e096fa833e997c07eb7685ee1677a4ba/themes) | MIT，Rosé Pine |
| `tango-dark.json` | Tango Dark | [mbadolato/iTerm2-Color-Schemes `vscode/Builtin Tango Dark.json`](https://github.com/mbadolato/iTerm2-Color-Schemes/blob/19f55a2996336261e92415c2c81ac677f0c230e0/vscode/Builtin%20Tango%20Dark.json)（GNOME Terminal 内置的 Tango 配色） | MIT，Mark Badolato |
| `atom-dark.json` | Atom Dark | [mbadolato/iTerm2-Color-Schemes `vscode/Atom.json`](https://github.com/mbadolato/iTerm2-Color-Schemes/blob/19f55a2996336261e92415c2c81ac677f0c230e0/vscode/Atom.json)（该仓库里 Atom 暗色终端配色的名字就是 `Atom`；`Atom One Dark` 是另一套） | MIT，Mark Badolato |
| `solarized-dark.json` / `solarized-light.json` | Solarized Dark / Light | VS Code 内置扩展 [`extensions/theme-solarized-{dark,light}`](https://github.com/microsoft/vscode/tree/adf84acb33e978b8c78cb4c9d2f7343766b1d315/extensions)（配色设计 Ethan Schoonover） | MIT，Microsoft |
| `dracula.json` | Dracula | [dracula/visual-studio-code `src/dracula.yml`](https://github.com/dracula/visual-studio-code/blob/b50e62e320906d5f57a8bf05fd6ddf23b890d6dd/src/dracula.yml)（YAML 锚点已展开成颜色值） | MIT，Dracula Theme |

加主题：从 VS Code 主题文件里拷 `colors` 中的上述键，补 `$source`、`license`，在 `../themes.ts` 的 `THEMES` 里登记；
`themes.test.ts` 会检查目录里的每个文件都已登记、都有这几个字段。

## 许可证全文

### microsoft/vscode（crew Dark / Light 的 16 色与选区、Solarized）

来源：<https://github.com/microsoft/vscode/blob/adf84acb33e978b8c78cb4c9d2f7343766b1d315/LICENSE.txt>

```text
MIT License

Copyright (c) 2015 - present Microsoft Corporation

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

### rose-pine/vscode

来源：<https://github.com/rose-pine/vscode/blob/d8f5ebe8e096fa833e997c07eb7685ee1677a4ba/LICENSE>

```text
MIT License

Copyright (c) 2021 Rosé Pine

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

### mbadolato/iTerm2-Color-Schemes（Tango Dark、Atom Dark）

来源：<https://github.com/mbadolato/iTerm2-Color-Schemes/blob/19f55a2996336261e92415c2c81ac677f0c230e0/LICENSE>

```text
MIT License

Copyright (c) 2011 to Present Mark Badolato

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

This license covers the iTerm-Color-Schemes repository collection of themes. 

The copyright/license for each individual theme belongs to the author of that theme.
```

### dracula/visual-studio-code

来源：<https://github.com/dracula/visual-studio-code/blob/b50e62e320906d5f57a8bf05fd6ddf23b890d6dd/LICENSE>

```text
The MIT License (MIT)

Copyright (c) 2016 Dracula Theme

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
