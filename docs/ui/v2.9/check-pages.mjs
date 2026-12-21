// 在仓库根目录运行 node docs/ui/v2.9/check-pages.mjs。只检查本地文件。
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
  if (!read("pages/" + id + ".html").includes('data-page="' + id + '"')) errors.push(id + " 页面标识不一致")
}
if (!html.length || Number(index.match(/<span id="count">(\d+)<\/span>/)?.[1]) !== html.length) errors.push("目录总数不符")

const pages = files.filter(f => /\.(md|html)$/.test(f)).map(f => "pages/" + f)
for (const name of ["index.html", "README.md", ...pages]) {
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
