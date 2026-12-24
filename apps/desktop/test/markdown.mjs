import assert from "node:assert/strict"
import { createRequire } from "node:module"
import { build } from "esbuild"
import React from "react"
import { renderToStaticMarkup } from "react-dom/server"
import { fileURLToPath } from "node:url"

const entry = fileURLToPath(new URL("../web/components/markdown.tsx", import.meta.url))
const bundled = await build({
  entryPoints: [entry],
  bundle: true,
  write: false,
  format: "cjs",
  platform: "node",
  external: ["react", "react/jsx-runtime"],
})
const mod = { exports: {} }
new Function("require", "exports", "module", bundled.outputFiles[0].text)(
  createRequire(import.meta.url),
  mod.exports,
  mod,
)
const { MarkdownView } = mod.exports
const render = (text) => renderToStaticMarkup(React.createElement(MarkdownView, { text }))

// P0-01: Empty list markers with trailing whitespace must terminate immediately and preserve content.
for (const tricky of ["- ", "* ", "• ", "- [ ] ", "- [x] ", "1. ", "1) ", "- \n* \n- [ ] \n1.   \n"]) {
  const start = performance.now()
  const html = render(tricky)
  assert.ok(performance.now() - start < 200, "rendering stalled on: " + JSON.stringify(tricky))
  assert.ok(html.includes("md-view"))
  for (const marker of tricky.trimEnd().split("\n")) assert.ok(html.includes(marker.trimEnd()), html)
}

// P1-05: Ordered lists preserve starting numbers and non-sequential clause numbering.
{
  const seq = render("3. 条款三\n4. 条款四")
  assert.ok(seq.includes('<ol start="3">'), seq)
  assert.ok(seq.includes("条款三") && seq.includes("条款四"))

  const clauses = render("1. 第一条\n3. 第三条\n7. 第七条")
  assert.ok(clauses.includes("md-ordered-explicit"), clauses)
  assert.ok(clauses.includes("1.") && clauses.includes("3.") && clauses.includes("7."))
  const numbered = render("001) 一\n002) 二")
  assert.ok(numbered.includes("001)") && numbered.includes("002)"), numbered)
}

// P1-05: Tables handle escaped pipes & inline code pipes, and never silently drop extra columns or explode cells.
{
  const escaped = render("| 名称 | 规则 |\n| --- | --- |\n| A\\|B | `x|y` |")
  assert.ok(escaped.includes("<table>"), escaped)
  assert.ok(escaped.includes("<td>A|B</td>"), escaped)
  assert.ok(escaped.includes("<td><code>x|y</code></td>"), escaped)

  const extraCol = render("| 列一 | 列二 |\n| --- | --- |\n| 值1 | 值2 | 绝不可丢失 |")
  assert.ok(!extraCol.includes("<table>"), "malformed wide row must fall back")
  assert.ok(extraCol.includes("绝不可丢失"), "extra column text must remain visible")

  for (const malformed of [
    "名称|数量|单价\n---|---|---\n备件|20",
    "名称|数量|单价\n---|---\n备件|20|10",
    "名称|数量\n---|---\n备件|`20",
  ]) {
    const html = render(malformed)
    assert.ok(html.includes('class="md-fallback"') && html.includes(malformed), html)
  }

  const header = "| " + Array.from({ length: 12 }, (_, i) => "C" + i).join(" | ") + " |"
  const sep = "| " + Array.from({ length: 12 }, () => "---").join(" | ") + " |"
  const row = "| " + Array.from({ length: 12 }, (_, i) => "V" + i).join(" | ") + " |"
  const hugeTable = [header, sep, ...Array.from({ length: 65 }, () => row)].join("\n")
  const t0 = performance.now()
  const hugeHtml = render(hugeTable)
  assert.ok(performance.now() - t0 < 250)
  assert.ok(!hugeHtml.includes("<table>"), "cell-budget overflow must fall back cleanly")
  const boundedTable = [header, sep, ...Array(25).fill(row)].join("\n")
  assert.ok(render(boundedTable).includes("<table>"))
  assert.ok(render(boundedTable + "\n\n" + boundedTable).includes('class="md-fallback"'))
}

// P1-05: Unclosed code fences, Unicode line breaks, raw HTML safety, and adversarial input bounds.
{
  const unclosed = render("```ts\nconst keep = 42\n不可丢失的尾行")
  assert.ok(unclosed.includes("const keep = 42") && unclosed.includes("不可丢失的尾行"))
  const prose = "```首行也是正文，不可丢失\n这里是下一行\n```"
  assert.ok(render(prose).includes(prose))
  assert.ok(render("```ts\nconst keep = 42\n```").includes('<pre class="md-code">'))

  const xss = render('# 标题 <script>alert(1)</script>\n\n- [ ] <img src=x onerror=1>\n\n正文\u2028第二行\u2029第三行')
  assert.ok(!xss.includes("<script>"))
  assert.ok(!xss.includes("<img"))
  assert.ok(xss.includes("&lt;script&gt;alert(1)&lt;/script&gt;"))
  assert.ok(xss.includes("第二行") && xss.includes("第三行"))

  const adversarialFences = Array.from({ length: 1500 }, () => "```").join("\n")
  const t0 = performance.now()
  const advHtml = render(adversarialFences)
  assert.ok(performance.now() - t0 < 250)
  assert.ok(advHtml.includes("md-view"))

  const oversized = "行\n".repeat(2500)
  const overHtml = render(oversized)
  assert.ok(overHtml.includes("md-fallback"))
}

console.log("Safe Markdown renderer termination, fidelity, resource bounds and XSS checks passed")
