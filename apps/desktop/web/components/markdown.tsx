import React from "react"

// Pure-React, linear-time, resource-bounded Markdown renderer for local task deliverables.
// Never uses dangerouslySetInnerHTML or evaluates raw HTML tags.
// Any malformed, oversized, or ambiguous structure falls back cleanly without losing content.
const MAX_CHARS = 128_000
const MAX_LINES = 2_000
const MAX_BLOCKS = 400
const MAX_TABLE_COLS = 16
const MAX_TABLE_ROWS = 100
const MAX_TABLE_CELLS = 600
const MAX_INLINE_TOKENS = 2_000

type InlineBudget = { count: number; exceeded: boolean }

function renderInline(text: string, budget: InlineBudget): React.ReactNode[] {
  const out: React.ReactNode[] = []
  let i = 0
  let key = 0
  let plain = ""
  const push = (node: React.ReactNode) => {
    budget.count++
    if (budget.count > MAX_INLINE_TOKENS) {
      budget.exceeded = true
      return false
    }
    out.push(node)
    return true
  }
  const flush = () => {
    if (!plain) return true
    const chunk = plain
    plain = ""
    return push(chunk)
  }
  while (i < text.length && !budget.exceeded) {
    if (text[i] === "`") {
      const end = text.indexOf("`", i + 1)
      if (end > i + 1) {
        if (!flush()) break
        if (!push(<code key={key++}>{text.slice(i + 1, end)}</code>)) break
        i = end + 1
        continue
      }
    }
    if (text[i] === "*" && text[i + 1] === "*") {
      const end = text.indexOf("**", i + 2)
      if (end > i + 2) {
        if (!flush()) break
        if (!push(<strong key={key++}>{text.slice(i + 2, end)}</strong>)) break
        i = end + 2
        continue
      }
    }
    plain += text[i++]
  }
  if (!budget.exceeded) flush()
  return out
}

function leadSpaces(line: string): number {
  let n = 0
  while (n < line.length && line[n] === " ") n++
  return n
}

function parseFenceOpen(line: string): number {
  const indent = leadSpaces(line)
  if (indent > 3) return 0
  let len = 0
  while (indent + len < line.length && line[indent + len] === "`") len++
  if (len < 3) return 0
  // An unsupported opener may contain actual prose. Do not hide it as metadata.
  const info = line.slice(indent + len).trim()
  if (info && !/^[A-Za-z0-9_+#.-]{1,64}$/.test(info)) return -1
  return len
}

function isFenceClose(line: string, fenceLen: number): boolean {
  const indent = leadSpaces(line)
  if (indent > 3) return false
  let len = 0
  while (indent + len < line.length && line[indent + len] === "`") len++
  if (len < fenceLen) return false
  for (let i = indent + len; i < line.length; i++) {
    if (line[i] !== " " && line[i] !== "\t") return false
  }
  return true
}

function parseHeading(line: string): { level: number; text: string } | null {
  let level = 0
  while (level < 4 && line[level] === "#") level++
  if (level === 0 || (line[level] !== " " && line[level] !== "\t")) return null
  const text = line.slice(level + 1).trim()
  return text ? { level, text } : null
}

function isHorizontalRule(line: string): boolean {
  const trimmed = line.trim()
  if (trimmed.length < 3) return false
  let marker = ""
  let count = 0
  for (let i = 0; i < trimmed.length; i++) {
    const ch = trimmed[i]
    if (ch === " " || ch === "\t") continue
    if (ch !== "-" && ch !== "*" && ch !== "_") return false
    if (!marker) marker = ch
    else if (ch !== marker) return false
    count++
  }
  return count >= 3
}

function parseBlockquote(line: string): string | null {
  const indent = leadSpaces(line)
  if (indent > 3 || line[indent] !== ">") return null
  let pos = indent + 1
  if (line[pos] === " " || line[pos] === "\t") pos++
  return line.slice(pos)
}

function parseChecklistItem(line: string): { checked: boolean; text: string } | null {
  const indent = leadSpaces(line)
  if (indent > 4) return null
  const bullet = line[indent]
  if (bullet !== "-" && bullet !== "*") return null
  let pos = indent + 1
  if (line[pos] !== " " && line[pos] !== "\t") return null
  while (pos < line.length && (line[pos] === " " || line[pos] === "\t")) pos++
  if (line[pos] !== "[" || line[pos + 2] !== "]") return null
  const mark = line[pos + 1]
  if (mark !== " " && mark !== "x" && mark !== "X") return null
  pos += 3
  if (line[pos] !== " " && line[pos] !== "\t") return null
  const text = line.slice(pos + 1).trim()
  if (!text) return null
  return { checked: mark !== " ", text }
}

function parseUnorderedItem(line: string): string | null {
  if (isHorizontalRule(line) || parseChecklistItem(line)) return null
  const indent = leadSpaces(line)
  if (indent > 4) return null
  const bullet = line[indent]
  if (bullet !== "-" && bullet !== "*" && bullet !== "•") return null
  const next = line[indent + 1]
  if (next !== " " && next !== "\t") return null
  const text = line.slice(indent + 2).trim()
  if (text === "[ ]" || text === "[x]" || text === "[X]") return null
  return text || null
}

function parseOrderedItem(line: string): { num: number; marker: string; text: string } | null {
  const indent = leadSpaces(line)
  if (indent > 4) return null
  let pos = indent
  while (pos < line.length && pos - indent < 9 && line[pos] >= "0" && line[pos] <= "9") pos++
  if (pos === indent) return null
  const punct = line[pos]
  if (punct !== "." && punct !== ")") return null
  const next = line[pos + 1]
  if (next !== " " && next !== "\t") return null
  const text = line.slice(pos + 2).trim()
  if (!text) return null
  const digits = line.slice(indent, pos)
  return { num: Number(digits), marker: digits + punct, text }
}

function splitTableRow(line: string): string[] | null {
  const trimmed = line.trim()
  if (!trimmed.includes("|")) return null
  const cells: string[] = []
  let current = ""
  let inCode = false
  let i = 0
  const hasLeadingPipe = trimmed.startsWith("|")
  const end = trimmed.endsWith("|") && !trimmed.endsWith("\\|") ? trimmed.length - 1 : trimmed.length
  if (hasLeadingPipe) i = 1
  while (i < end) {
    const ch = trimmed[i]
    if (ch === "\\" && !inCode && i + 1 < end && trimmed[i + 1] === "|") {
      current += "|"
      i += 2
      continue
    }
    if (ch === "`") {
      inCode = !inCode
      current += ch
      i++
      continue
    }
    if (ch === "|" && !inCode) {
      if (cells.length + 1 >= MAX_TABLE_COLS) return null
      cells.push(current.trim())
      current = ""
      i++
      continue
    }
    current += ch
    i++
  }
  if (inCode) return null
  cells.push(current.trim())
  if (cells.length === 1 && !hasLeadingPipe) return null
  return cells
}

function isTableSeparatorCell(cell: string): boolean {
  if (cell.length < 3) return false
  let start = 0
  let end = cell.length
  if (cell[start] === ":") start++
  if (cell[end - 1] === ":") end--
  if (end - start < 3) return false
  for (let i = start; i < end; i++) {
    if (cell[i] !== "-") return false
  }
  return true
}

// Paragraph lookahead inspects only the next line. Never rescan an invalid table.
function startsTable(lines: string[], index: number): boolean {
  const sep = lines[index + 1]
  return !!sep && lines[index].includes("|") && sep.includes("|") && sep.includes("-") && /^[|: \t-]+$/.test(sep)
}

function parseTable(lines: string[], start: number): { headers: string[]; rows: string[][]; next: number } | null {
  const headers = splitTableRow(lines[start])
  const sep = splitTableRow(lines[start + 1])
  if (!headers || !sep || headers.length === 0 || headers.length > MAX_TABLE_COLS) return null
  if (sep.length !== headers.length || !sep.every(isTableSeparatorCell)) return null
  const rows: string[][] = []
  let i = start + 2
  while (i < lines.length && lines[i].includes("|")) {
    const cells = splitTableRow(lines[i])
    // Preserve malformed rows verbatim rather than inventing or discarding data.
    if (!cells || cells.length !== headers.length) return null
    rows.push(cells)
    if (rows.length > MAX_TABLE_ROWS || (rows.length + 1) * headers.length > MAX_TABLE_CELLS) return null
    i++
  }
  return { headers, rows, next: i }
}

function startsStructuralBlock(lines: string[], index: number): boolean {
  const line = lines[index]
  if (!line.trim()) return true
  return (
    parseFenceOpen(line) !== 0 ||
    parseHeading(line) !== null ||
    isHorizontalRule(line) ||
    parseBlockquote(line) !== null ||
    parseChecklistItem(line) !== null ||
    parseUnorderedItem(line) !== null ||
    parseOrderedItem(line) !== null ||
    startsTable(lines, index)
  )
}

function fallbackView(text: string) {
  return (
    <div className="md-view">
      <p className="md-fallback-note">文档较长或格式无法完整排版，已显示原文。</p>
      <pre className="md-fallback">{text}</pre>
    </div>
  )
}

export function MarkdownView({ text }: { text: string }) {
  if (text.length > MAX_CHARS) return fallbackView(text)
  const normalized = text.replace(/\r\n?|\u2028|\u2029/g, "\n")
  const lines = normalized.split("\n")
  if (lines.length > MAX_LINES) return fallbackView(text)
  const blocks: React.ReactNode[] = []
  const budget: InlineBudget = { count: 0, exceeded: false }
  let cellsLeft = MAX_TABLE_CELLS
  let previous = -1
  let i = 0
  let key = 0

  while (i < lines.length) {
    if (i <= previous || blocks.length >= MAX_BLOCKS || budget.exceeded) return fallbackView(text)
    previous = i
    const line = lines[i]
    if (!line.trim()) {
      i++
      continue
    }

    // Fenced code block (only if properly closed so unclosed fences never hide content)
    const fence = parseFenceOpen(line)
    if (fence < 0) return fallbackView(text)
    if (fence > 0) {
      let closeAt = i + 1
      while (closeAt < lines.length && !isFenceClose(lines[closeAt], fence)) closeAt++
      if (closeAt === lines.length) return fallbackView(text)
      blocks.push(
        <pre className="md-code" key={key++}>
          <code>{lines.slice(i + 1, closeAt).join("\n")}</code>
        </pre>,
      )
      i = closeAt + 1
      continue
    }

    // Heading
    const heading = parseHeading(line)
    if (heading) {
      const content = renderInline(heading.text, budget)
      if (heading.level === 1) blocks.push(<h2 className="md-h1" key={key++}>{content}</h2>)
      else if (heading.level === 2) blocks.push(<h3 className="md-h2" key={key++}>{content}</h3>)
      else blocks.push(<h4 className="md-h3" key={key++}>{content}</h4>)
      i++
      continue
    }

    // Horizontal rule
    if (isHorizontalRule(line)) {
      blocks.push(<hr key={key++} />)
      i++
      continue
    }

    // Blockquote
    if (parseBlockquote(line) !== null) {
      const quoteLines: string[] = []
      while (i < lines.length) {
        const q = parseBlockquote(lines[i])
        if (q === null) break
        quoteLines.push(q)
        i++
      }
      blocks.push(
        <blockquote key={key++}>
          {quoteLines.map((q, idx) => <p key={idx}>{renderInline(q, budget)}</p>)}
        </blockquote>,
      )
      continue
    }

    // Markdown table
    if (startsTable(lines, i)) {
      const table = parseTable(lines, i)
      if (!table) return fallbackView(text)
      cellsLeft -= (table.rows.length + 1) * table.headers.length
      if (cellsLeft < 0) return fallbackView(text)
      blocks.push(
        <div className="md-table-wrap" key={key++}>
          <table>
            <thead>
              <tr>{table.headers.map((h, idx) => <th key={idx}>{renderInline(h, budget)}</th>)}</tr>
            </thead>
            <tbody>
              {table.rows.map((r, rIdx) => (
                <tr key={rIdx}>
                  {r.map((cell, cIdx) => <td key={cIdx}>{renderInline(cell, budget)}</td>)}
                </tr>
              ))}
            </tbody>
          </table>
        </div>,
      )
      i = table.next
      continue
    }

    // Checklist
    const firstCheck = parseChecklistItem(line)
    if (firstCheck) {
      const items: { checked: boolean; text: string }[] = [firstCheck]
      i++
      while (i < lines.length) {
        const nextItem = parseChecklistItem(lines[i])
        if (!nextItem) break
        items.push(nextItem)
        i++
      }
      blocks.push(
        <ul className="md-checklist" key={key++}>
          {items.map((item, idx) => (
            <li key={idx} data-checked={item.checked ? "true" : "false"}>
              <span className="md-box" aria-hidden="true">{item.checked ? "✓" : ""}</span>
              <span>{renderInline(item.text, budget)}</span>
            </li>
          ))}
        </ul>,
      )
      continue
    }

    // Unordered list
    const firstBullet = parseUnorderedItem(line)
    if (firstBullet !== null) {
      const items: string[] = [firstBullet]
      i++
      while (i < lines.length) {
        const nextItem = parseUnorderedItem(lines[i])
        if (nextItem === null) break
        items.push(nextItem)
        i++
      }
      blocks.push(
        <ul key={key++}>
          {items.map((item, idx) => <li key={idx}>{renderInline(item, budget)}</li>)}
        </ul>,
      )
      continue
    }

    // Ordered list (preserve exact clause numbering; never renumber non-sequential clauses)
    const firstOrdered = parseOrderedItem(line)
    if (firstOrdered) {
      const items: { num: number; marker: string; text: string }[] = [firstOrdered]
      i++
      while (i < lines.length) {
        const nextItem = parseOrderedItem(lines[i])
        if (!nextItem) break
        items.push(nextItem)
        i++
      }
      const sequential = items.every((item, idx) => item.marker === String(items[0].num + idx) + ".")
      if (sequential) {
        blocks.push(
          <ol start={items[0].num} key={key++}>
            {items.map((item, idx) => <li key={idx}>{renderInline(item.text, budget)}</li>)}
          </ol>,
        )
      } else {
        blocks.push(
          <ol className="md-ordered-explicit" key={key++}>
            {items.map((item, idx) => (
              <li key={idx}>
                <span className="md-num">{item.marker}</span>
                <span>{renderInline(item.text, budget)}</span>
              </li>
            ))}
          </ol>,
        )
      }
      continue
    }

    // Paragraph (always advances at least one line)
    const para: string[] = [line]
    i++
    while (i < lines.length && !startsStructuralBlock(lines, i)) {
      para.push(lines[i++])
    }
    blocks.push(
      <p key={key++}>
        {para.map((part, idx) => (
          <React.Fragment key={idx}>
            {idx > 0 && <br />}
            {renderInline(part, budget)}
          </React.Fragment>
        ))}
      </p>,
    )

  }

  if (budget.exceeded) return fallbackView(text)
  return <div className="md-view">{blocks}</div>
}
