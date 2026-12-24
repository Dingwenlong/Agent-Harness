// 在仓库根目录运行 node docs/ui/v0.2/check-pages.mjs。只检查本地文件。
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

// 固定本版交互样例，避免后续桌面包升级改写已验收基线。
// 当前桌面版本另由 apps/desktop/test/centaurus.mjs 按包版本验证。
const packageVersion = "0.2.0-alpha.6"
const version = "v" + packageVersion.split(/[+-]/, 1)[0]
for (const [source, style] of [["index.html","catalog.css"],["preview.js","desktop.css"]]) {
  const titleVersion = read(source).match(/Centaurus(?:<\/strong>|<\/span>)?<span class="shell-beta">Alpha <span class="shell-version">([^<]+)<\/span><\/span>/)?.[1]
  if (titleVersion !== version) errors.push(source + " 应在 Centaurus 后的 Alpha 标签内显示 " + version)
  if (!/\.shell-beta\s*\{[^}]*border:\s*1px solid currentColor/.test(read(style))) errors.push(style + " 缺少 Alpha 描边")
}
for (const [name, terms] of Object.entries({
  "README.md": ["V0.2.0 Alpha", packageVersion, "Alpha " + version, "desktop-shell.md", "agent-console.html", "conversation-selection.html", "task-detail.md"],
  "workspace-spec.md": ["Alpha " + version],
  "index.html": ["V0.2.0 Alpha"],
  "pages/settings.html": ["外观", "模型与授权", "数据与核对", "V0.2.0 Alpha", packageVersion],
  "pages/chatgpt-text.html": ["页内发送", "已授权"],
  "pages/chatgpt-team.html": ["最多 3 轮、7 次套餐请求"],
  "pages/library.html": ["文件与成果", "知识笔记", "相关知识", "提炼知识"],
  "pages/knowledge.html": ["文件与成果", "知识笔记", "确认生效", "查看来源"],
  ...Object.fromEntries(["home", "conversation", "custom-models", "api-history"].map(id => ["pages/" + id + ".html", ["OpenAI", "Claude", "Gemini", "DeepSeek"]])),
})) {
  for (const term of terms) if (!read(name).includes(term)) errors.push(name + " 缺少 " + term)
}
if (read("pages/chatgpt-text.html").includes('href="review.html"')) errors.push("普通文本不应打开核对窗")
if (html.length < 33) errors.push("本版继承回归至少应保留 33 组页面")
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
