// 在仓库根目录运行 node docs/ui/v0.1/check-pages.mjs。只检查本地文件。
import {existsSync, readFileSync, readdirSync} from "node:fs"

const root = new URL("./", import.meta.url)
const read = name => readFileSync(new URL(name, root), "utf8")
const files = readdirSync(new URL("pages/", root))
const names = ext => files.filter(file => file.endsWith(ext)).map(file => file.slice(0, -ext.length))
const index = read("index.html")
const readme = read("README.md")
const html = names(".html")
const docs = names(".md")
const catalog = Array.from(index.matchAll(/<a href="pages\/([^"]+)\.html" data-id="([^"]+)"[^>]*>([^<]+)<\/a>/g))
const table = Array.from(readme.matchAll(/^\| \[([^\]]+)\]\(pages\/([^)]+)\.md\) \| \[打开\]\(pages\/([^)]+)\.html\)/gm))
const errors = []

// 跨页共用的壳层与候选稿独立渲染，避免其中一处漏掉版本或徽标。
// 固定 94c0d04 的历史外观。当前桌面包另由 apps/desktop/test/centaurus.mjs 核对。
const packageVersion = "0.1.0-beta.1"
const version = "v" + packageVersion.split(/[+-]/, 1)[0]
for (const [source, style] of [["index.html","catalog.css"],["preview.js","desktop.css"],["workspace-panel.html","workspace-panel.html"]]) {
  const titleVersion = read(source).match(/Centaurus(?:<\/strong>|<\/span>)?<span class="shell-beta">Beta <span class="shell-version">([^<]+)<\/span><\/span>/)?.[1]
  if (titleVersion !== version) errors.push(source + " 应在 Centaurus 后的 Beta 标签内显示 " + version)
  if (!/\.shell-beta\s*\{[^}]*border:\s*1px solid currentColor/.test(read(style))) errors.push(style + " 缺少 Beta 描边")
}
for (const [name, terms] of Object.entries({
  "README.md": ["V0.1 Beta", packageVersion, "Beta " + version, "V0.2"],
  "workspace-spec.md": ["Beta " + version],
  "index.html": ["V0.1 Beta"],
  "pages/settings.html": ["外观", "模型与授权", "数据与核对", "V0.1 Beta", packageVersion],
  "pages/library.html": ["文件与成果", "知识笔记", "相关知识", "提炼知识"],
  "pages/knowledge.html": ["文件与成果", "知识笔记", "确认生效", "查看来源"],
  ...Object.fromEntries(["home", "conversation", "custom-models", "api-history"].map(id => ["pages/" + id + ".html", ["OpenAI", "Claude", "Gemini", "DeepSeek"]])),
})) {
  for (const term of terms) if (!read(name).includes(term)) errors.push(name + " 缺少 " + term)
}
for (const name of ["pages/extensions.html", "pages/plugins.html"]) {
  if (!/>插件<.*>Skill<.*>迷你应用</.test(read(name))) errors.push(name + " 扩展分类缺失或顺序不符")
}

for (const id of new Set([...html, ...docs, ...catalog.map(m => m[2]), ...table.map(m => m[2])])) {
  if (!html.includes(id) || !docs.includes(id)) {
    errors.push(id + " 缺少同名说明或交互稿")
    continue
  }
  const title = read("pages/" + id + ".md").split(/\r?\n/, 1)[0].replace(/^# /, "")
  const entries = catalog.filter(m => m[2] === id)
  const rows = table.filter(m => m[2] === id)
  if (entries.length !== 1 || entries[0][1] !== id || entries[0][3] !== title) errors.push(id + " 与交互目录不一致")
  if (rows.length !== 1 || rows[0][3] !== id || rows[0][1] !== title) errors.push(id + " 与设计说明索引不一致")
  const page = read("pages/" + id + ".html")
  if (!page.includes('src="../preview.js"') || !page.includes('href="../desktop.css"')) errors.push(id + " 未使用通用桌面外观")
  if (!page.includes('data-page="' + id + '"')) errors.push(id + " 页面标识不一致")
}
if (!html.length || Number(index.match(/<span id="count">(\d+)<\/span>/)?.[1]) !== html.length) errors.push("目录总数不符")

const pages = files.filter(f => /\.(md|html)$/.test(f)).map(f => "pages/" + f)
for (const name of ["index.html", "README.md", "resource-library.md", "workspace-spec.md", ...pages]) {
  const refs = name.endsWith(".html") ? / (?:src|href)="([^"]+)"/g : /\[[^\]]*\]\(([^)]+)\)/g
  for (const [, ref] of read(name).matchAll(refs)) {
    const url = new URL(ref, new URL(name, root))
    if (url.protocol === "file:" && !existsSync(url)) errors.push(name + " 找不到 " + ref)
  }
}
if (errors.length) {
  console.error(errors.join("\n"))
  process.exitCode = 1
} else {
  console.log(html.length + " 组页面、两个目录与本地文件链接检查通过。")
}
